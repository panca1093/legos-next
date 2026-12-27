import type { Client, Schema } from './client';

export type StreamEvent = { op: 'event'; seq: number; topic: string; type: string; data: unknown };
type ConnectionState = 'connecting' | 'connected' | 'offline';

export async function streamUrl(client: Client, target: Schema['StreamTicketInput']) {
  const { data } = await client.request<Schema['StreamTicket']>('/stream-tickets', 'POST', target);
  const path = target.target === 'stream' ? '/stream' : `/terminals/${encodeURIComponent(target.terminal_id)}/stream`;
  const url = new URL(`/api/v1${path}`, client.origin);
  url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
  url.searchParams.set('ticket', data.ticket);
  return url;
}

export class StreamClient {
  private socket?: WebSocket;
  private retry?: ReturnType<typeof setTimeout>;
  private stopped = false;
  private delay = 300;

  constructor(
    private client: Client,
    private topics: string[],
    /** Without a number, `resync` runs before the first connection. */
    private seq: number | undefined,
    private event: (event: StreamEvent) => void,
    private state: (state: ConnectionState) => void,
    private resync: () => Promise<number>,
  ) {}

  async connect() {
    if (this.stopped) return;
    try {
      this.seq ??= await this.resync();
      if (this.stopped) return;
      this.state('connecting');
      const url = await streamUrl(this.client, { target: 'stream' });
      if (this.stopped) return;
      const socket = new WebSocket(url);
      this.socket = socket;
      socket.onopen = () => {
        socket.send(JSON.stringify({ op: 'hello', client: { platform: 'desktop', version: '0.1.0' } }));
        socket.send(JSON.stringify({ op: 'subscribe', topics: this.topics }));
        socket.send(JSON.stringify({ op: 'resume', after: this.seq }));
      };
      socket.onmessage = (message) => {
        if (this.stopped || socket !== this.socket) return;
        const frame = JSON.parse(message.data);
        if (frame.op === 'welcome') {
          this.delay = 300;
          this.state('connected');
        } else if (frame.op === 'resync_required') {
          this.resync().then((seq) => {
            if (this.stopped || socket !== this.socket || socket.readyState !== WebSocket.OPEN) return;
            this.seq = seq;
            socket.send(JSON.stringify({ op: 'resume', after: seq }));
          }).catch(() => socket.close());
        } else if (frame.op === 'event' && frame.seq > this.seq!) {
          this.event(frame);
          this.seq = frame.seq;
        }
      };
      socket.onclose = () => { if (socket === this.socket) this.reconnect(); };
    } catch {
      this.reconnect();
    }
  }

  setTopics(topics: string[]) {
    const removed = this.topics.filter((topic) => !topics.includes(topic));
    const added = topics.filter((topic) => !this.topics.includes(topic));
    this.topics = topics;
    if (this.socket?.readyState !== WebSocket.OPEN) return added;
    if (removed.length) this.socket.send(JSON.stringify({ op: 'unsubscribe', topics: removed }));
    if (added.length) this.socket.send(JSON.stringify({ op: 'subscribe', topics: added }));
    return added;
  }

  private reconnect() {
    if (this.stopped) return;
    this.state('offline');
    this.retry = setTimeout(() => void this.connect(), this.delay);
    this.delay = Math.min(this.delay * 2, 5_000);
  }

  close() {
    this.stopped = true;
    clearTimeout(this.retry);
    this.socket?.close();
  }
}
