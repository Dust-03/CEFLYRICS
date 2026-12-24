import { existsSync } from 'node:fs';
import Database from 'better-sqlite3';
import { afterAll, describe, expect, test } from 'vitest';
import { BibleService } from '../../src/main/bible/service';
import { openDatabase } from '../../src/main/db/database';
import { BOOK_GROUPS, bookShortName } from '../../src/shared/bible-groups';
import { parseReference } from '../../src/shared/reference';

test('los grupos cubren los 66 libros sin repetir', () => {
  const books = BOOK_GROUPS.flatMap(({ from, to }) => Array.from({ length: to - from + 1 }, (_, i) => from + i));
  expect(books).toEqual(Array.from({ length: 66 }, (_, i) => i + 1));
});

test('cada libro tiene una etiqueta corta distinta', () => {
  const labels = Array.from({ length: 66 }, (_, i) => bookShortName(i + 1));
  expect(new Set(labels).size).toBe(66);
  expect(labels[0]).toBe('Gn');
  expect(labels[8]).toBe('1 S');
  expect(labels[56]).toBe('Flm');
  // Cada abreviatura se puede escribir en el buscador y lleva a su libro.
  labels.forEach((label, i) => expect(parseReference(`${label} 1`)?.book).toBe(i + 1));
});

test('al borrar una biblia y volver a importarla, usa los nombres nuevos', () => {
  const memory = openDatabase(':memory:');
  const service = new BibleService(memory);
  const add = (name: string) => {
    const id = memory
      .prepare(
        `INSERT INTO bibles (code, name, language, versification, license_kind)
         VALUES ('PRU', 'Prueba', 'es', 'kjv', 'user_imported')`,
      )
      .run().lastInsertRowid;
    memory.prepare('INSERT INTO bible_books (bible_id, book_no, name) VALUES (?, 1, ?)').run(id, name);
    memory.prepare("INSERT INTO verses (bible_id, vid, text) VALUES (?, 1001001, 'texto')").run(id);
  };

  add('Génesis');
  expect(service.verse('PRU', 1001001)?.label).toBe('Génesis 1:1');
  memory.prepare('DELETE FROM bibles').run();
  add('Bereshit');
  expect(service.verse('PRU', 1001001)?.label).toBe('Bereshit 1:1');
  expect(service.books('PRU')).toEqual([{ book: 1, name: 'Bereshit', chapters: 1 }]);
  memory.close();
});

const FILE = 'resources/bibles.db';
const present = existsSync(FILE);
const db = present ? new Database(FILE, { readonly: true }) : null;
const bible = db ? new BibleService(db) : null;
afterAll(() => db?.close());

describe.skipIf(!present)('búsqueda en la base real', () => {
  test('lista las versiones con el español primero', () => {
    expect(bible!.list().map((b) => b.code)).toEqual(['RV1909', 'KJV', 'WEB', 'BSB']);
  });

  test('cuenta bien los capítulos', () => {
    const books = bible!.books('RV1909');
    expect(books).toHaveLength(66);
    expect(books[18]).toEqual({ book: 19, name: 'Salmos', chapters: 150 });
    expect(books[64].chapters).toBe(1);
  });

  test('una cita trae sus versículos con etiqueta', () => {
    const result = bible!.search('RV1909', '1 co 13:4-7');
    expect(result.kind).toBe('reference');
    expect(result.verses.map((v) => v.label)).toEqual([
      '1 Corintios 13:4',
      '1 Corintios 13:5',
      '1 Corintios 13:6',
      '1 Corintios 13:7',
    ]);
  });

  test('un capítulo entero y una cita que no existe', () => {
    expect(bible!.chapter('RV1909', 19, 23)).toHaveLength(6);
    expect(bible!.chapterVerseIds('RV1909', 19, 23)).toEqual([
      19023001, 19023002, 19023003, 19023004, 19023005, 19023006,
    ]);
    expect(bible!.search('RV1909', 'juan 99:1').verses).toEqual([]);
  });

  test('busca un solo versículo sin cargar el capítulo', () => {
    expect(bible!.verse('RV1909', 19023002)).toEqual({
      vid: 19023002,
      text: 'En lugares de delicados pastos me hará yacer: junto á aguas de reposo me pastoreará.',
      label: 'Salmos 23:2',
    });
    expect(bible!.verse('RV1909', 19023999)).toBeUndefined();
  });

  test('una palabra busca en el texto, con prefijo y sin acentos', () => {
    const result = bible!.search('RV1909', 'unigeni');
    expect(result.kind).toBe('text');
    expect(result.verses.some((v) => v.label === 'Juan 3:16')).toBe(true);
  });

  test('la palabra exacta va antes que las que empiezan igual', () => {
    const verses = bible!.search('RV1909', 'amor').verses;
    expect(verses.slice(0, 20).every((v) => /(^|\P{L})amor(\P{L}|$)/iu.test(v.text))).toBe(true);
    expect(verses.at(-1)?.text).toMatch(/amor/i);
  });

  test('la sintaxis de FTS5 no rompe la búsqueda', () => {
    for (const query of ['"', 'dios"', 'NEAR(', 'a AND', '*', '-', 'x:y']) {
      expect(() => bible!.search('RV1909', query)).not.toThrow();
    }
  });

  test('responde en menos de 100 ms aun con muchos resultados', () => {
    // Vale la mejor de tres: la primera lee del disco, y con la PC ocupada una suelta mide cualquier cosa.
    for (const query of ['jehová', 'dios', 'y', 'sal 119']) {
      const times = [1, 2, 3].map(() => {
        const start = performance.now();
        bible!.search('RV1909', query);
        return performance.now() - start;
      });
      expect(Math.min(...times), query).toBeLessThan(100);
    }
  });
});
