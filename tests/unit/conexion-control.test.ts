import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { connect } from '../../src/renderer/control/connection';
import { ASK_MS } from '../../src/shared/lan';

class Socket {
  static OPEN = 1;
  static last: Socket;
  readyState = Socket.OPEN;
  sent: string[] = [];
  onmessage?: (event: { data: string }) => void;
  constructor() {
    Socket.last = this;
  }
  send(data: string) {
    this.sent.push(data);
    // La PC contesta los pings: la conexión sigue viva aunque no conteste el pedido.
    if (data.includes('"ping"')) this.onmessage?.({ data: '{"t":"pong","c":0,"s":0}' });
  }
  close() {}
}

const noop = () => {};
const listeners = {
  onState: noop,
  onOnline: noop,
  onShortcuts: noop,
  onTimers: noop,
  onMedia: noop,
  onThemes: noop,
  onSongs: noop,
  onKeys: noop,
  onRejected: noop,
};

let connection: ReturnType<typeof connect>;

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('WebSocket', Socket);
  vi.stubGlobal('location', { host: 'pc:8787' });
  connection = connect('token', listeners);
});

afterEach(() => {
  connection.stop();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

// Cómo termina un pedido después de esperar un rato.
function follow(method: string) {
  const seen = { result: 'esperando' };
  connection.call<string>(method).then(
    (value) => (seen.result = value),
    (reason: Error) => (seen.result = reason.message),
  );
  return seen;
}

test('si la PC no contesta, el pedido falla en vez de esperar para siempre', async () => {
  const search = follow('songs.search');
  const permission = follow('data.request');
  await vi.advanceTimersByTimeAsync(16_000);
  expect(search.result).toBe('La PC no respondió');
  // El permiso lo contesta alguien en la PC: se le da su tiempo.
  expect(permission.result).toBe('esperando');
  await vi.advanceTimersByTimeAsync(ASK_MS);
  expect(permission.result).toBe('La PC no respondió');
});

test('una respuesta a tiempo no se pisa con el vencimiento', async () => {
  const search = follow('songs.search');
  const { id } = JSON.parse(Socket.last.sent.at(-1)!) as { id: number };
  Socket.last.onmessage!({ data: JSON.stringify({ id, r: 'listo' }) });
  await vi.advanceTimersByTimeAsync(20_000);
  expect(search.result).toBe('listo');
});
