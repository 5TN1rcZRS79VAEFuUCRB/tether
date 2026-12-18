// A line-delimited JSON-RPC client for `tether-cli --data <dir> rpc`.
// One child process per bot device: the device's SQLCipher database must not
// be opened twice, so every caller in this Gateway shares one client.

import { spawn } from "node:child_process";
import { createInterface } from "node:readline";

const REQUEST_TIMEOUT_MS = 60_000;
const MAX_BACKOFF_MS = 30_000;

export class TetherRpcClient {
  constructor({ cliPath, dataDir, log }) {
    this.cliPath = cliPath;
    this.dataDir = dataDir;
    this.log = log ?? (() => {});
    this.child = null;
    this.nextId = 1;
    this.pending = new Map();
    this.listeners = new Set();
    this.stateListeners = new Set();
    this.watching = false;
    this.stopped = false;
    this.backoffMs = 1000;
    this.restartTimer = null;
    this.ready = null;
  }

  /** Start the child if it isn't running; resolves once `whoami` answers. */
  start() {
    if (this.stopped) return Promise.reject(new Error("Tether RPC client is stopped."));
    if (this.ready) return this.ready;
    this.ready = this.#spawn().catch((error) => {
      this.ready = null;
      throw error;
    });
    return this.ready;
  }

  async #spawn() {
    const child = spawn(this.cliPath, ["--data", this.dataDir, "rpc"], {
      stdio: ["pipe", "pipe", "pipe"],
      env: { ...process.env, RUST_LOG: process.env.TETHER_RUST_LOG ?? "warn" },
    });
    this.child = child;
    const lines = createInterface({ input: child.stdout });
    lines.on("line", (line) => this.#onLine(line));
    const stderr = createInterface({ input: child.stderr });
    stderr.on("line", (line) => this.log("warn", `tether-cli: ${line}`));
    const spawnedAt = Date.now();
    child.on("exit", (code, signal) => {
      if (this.child !== child) return;
      this.child = null;
      this.ready = null;
      const error = new Error(`tether-cli rpc exited (code ${code ?? "none"}, signal ${signal ?? "none"})`);
      for (const { reject, timer } of this.pending.values()) {
        clearTimeout(timer);
        reject(error);
      }
      this.pending.clear();
      this.#emitState({ connected: false, error: error.message });
      if (this.stopped) return;
      if (Date.now() - spawnedAt > 60_000) this.backoffMs = 1000;
      const delay = this.backoffMs;
      this.backoffMs = Math.min(this.backoffMs * 2, MAX_BACKOFF_MS);
      this.log("warn", `${error.message}; restarting in ${delay}ms`);
      this.restartTimer = setTimeout(() => {
        this.restartTimer = null;
        this.start()
          .then(() => (this.watching ? this.call("watch.subscribe") : undefined))
          .catch((err) => this.log("error", `tether-cli restart failed: ${String(err)}`));
      }, delay);
    });
    child.on("error", (error) => this.log("error", `tether-cli spawn failed: ${error.message}`));
    const me = await this.call("whoami", {}, 15_000);
    this.account = me;
    this.#emitState({ connected: true, account: me });
    return me;
  }

  #onLine(line) {
    let message;
    try {
      message = JSON.parse(line);
    } catch {
      this.log("warn", "tether-cli rpc wrote a line that is not JSON");
      return;
    }
    if (message.id !== undefined && message.id !== null && (message.result !== undefined || message.error)) {
      const entry = this.pending.get(message.id);
      if (!entry) return;
      this.pending.delete(message.id);
      clearTimeout(entry.timer);
      if (message.error) entry.reject(new Error(message.error.message ?? "tether rpc error"));
      else entry.resolve(message.result);
      return;
    }
    if (message.method === "message" && message.params) {
      for (const listener of this.listeners) {
        try {
          listener(message.params);
        } catch (error) {
          this.log("error", `tether message listener failed: ${String(error)}`);
        }
      }
    }
  }

  #emitState(state) {
    for (const listener of this.stateListeners) listener(state);
  }

  call(method, params = {}, timeoutMs = REQUEST_TIMEOUT_MS) {
    const child = this.child;
    if (!child || !child.stdin.writable) return Promise.reject(new Error("tether-cli rpc is not running"));
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`tether rpc ${method} timed out`));
      }, timeoutMs);
      this.pending.set(id, { resolve, reject, timer });
      child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", id, method, params })}\n`);
    });
  }

  /** Start (if needed), then call. */
  async request(method, params, timeoutMs) {
    await this.start();
    return await this.call(method, params, timeoutMs);
  }

  onMessage(listener) {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  onState(listener) {
    this.stateListeners.add(listener);
    return () => this.stateListeners.delete(listener);
  }

  async subscribe() {
    this.watching = true;
    return await this.request("watch.subscribe");
  }

  async unsubscribe() {
    this.watching = false;
    if (this.child) await this.call("watch.unsubscribe").catch(() => {});
  }

  stop() {
    this.stopped = true;
    this.watching = false;
    if (this.restartTimer) clearTimeout(this.restartTimer);
    const child = this.child;
    this.child = null;
    this.ready = null;
    if (child) {
      child.stdin.end();
      setTimeout(() => child.kill("SIGTERM"), 5_000).unref();
    }
  }
}

const shared = new Map();

/** The one client for this device folder, shared by inbound and outbound. */
export function getSharedTetherClient(account, log) {
  const key = `${account.cliPath}\0${account.dataDir}`;
  let client = shared.get(key);
  if (!client || client.stopped) {
    client = new TetherRpcClient({ cliPath: account.cliPath, dataDir: account.dataDir, log });
    shared.set(key, client);
  }
  return client;
}

export function releaseSharedTetherClient(account) {
  const key = `${account.cliPath}\0${account.dataDir}`;
  const client = shared.get(key);
  if (client) {
    client.stop();
    shared.delete(key);
  }
}
