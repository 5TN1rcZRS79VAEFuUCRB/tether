import { DEFAULT_ACCOUNT_ID } from "openclaw/plugin-sdk/account-id";
import { buildChannelOutboundSessionRoute } from "openclaw/plugin-sdk/channel-core";
import { defineStableChannelIngressIdentity } from "openclaw/plugin-sdk/channel-ingress-runtime";
import { createMessageReceiptFromOutboundResults } from "openclaw/plugin-sdk/channel-outbound";
import { requireRuntimeConfig } from "openclaw/plugin-sdk/plugin-config-runtime";
import { sanitizeAssistantVisibleText } from "openclaw/plugin-sdk/text-chunking";
import { getSharedTetherClient, releaseSharedTetherClient } from "./rpc-client.js";
import { getOptionalTetherRuntime } from "./runtime.js";

export const CHANNEL_ID = "tether";
export const DEFAULT_TEXT_CHUNK_LIMIT = 4000;

// ---------- accounts (one bot device per Gateway) ----------

export function listTetherAccountIds(cfg) {
  return cfg?.channels?.tether ? [DEFAULT_ACCOUNT_ID] : [];
}

export function resolveTetherAccount({ cfg }) {
  const section = cfg?.channels?.tether ?? {};
  const cliPath = typeof section.cliPath === "string" ? section.cliPath.trim() : "";
  const dataDir = typeof section.dataDir === "string" ? section.dataDir.trim() : "";
  return {
    accountId: DEFAULT_ACCOUNT_ID,
    enabled: section.enabled !== false,
    name: typeof section.name === "string" ? section.name : undefined,
    configured: Boolean(cliPath && dataDir),
    cliPath,
    dataDir,
    config: section,
  };
}

export function tetherAccountDetails(account) {
  return { cliPath: account.cliPath, dataDir: account.dataDir };
}

export function tetherLog(level, message) {
  const logger = getOptionalTetherRuntime()?.logging?.getChildLogger?.({ channel: CHANNEL_ID });
  const fn = logger?.[level] ?? logger?.info;
  if (fn) fn.call(logger, message);
}

export function clientFor(account) {
  if (!account.configured) {
    throw new Error("Tether is not configured (need channels.tether.cliPath and channels.tether.dataDir).");
  }
  return getSharedTetherClient(account, tetherLog);
}

export function releaseClientFor(account) {
  if (account.configured) releaseSharedTetherClient(account);
}

// ---------- identity: Tether user ids are UUIDs; usernames are mutable ----------

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const USERNAME = /^@?[a-z0-9_.-]{1,64}$/i;

export function normalizeTetherAllowEntry(raw) {
  let value = String(raw ?? "").trim().toLowerCase();
  if (value.startsWith("tether:")) value = value.slice(7);
  if (value.startsWith("user:")) value = value.slice(5);
  return value.trim();
}

function normalizeStableEntry(value) {
  const normalized = normalizeTetherAllowEntry(value);
  return UUID.test(normalized) ? normalized : null;
}

function normalizeUsernameEntry(value) {
  const normalized = normalizeTetherAllowEntry(value);
  if (!normalized.startsWith("@") || !USERNAME.test(normalized)) return null;
  return normalized;
}

const lower = (value) => String(value ?? "").trim().toLowerCase();

export const tetherIngressIdentity = defineStableChannelIngressIdentity({
  key: "tether-id",
  authentication: "asserted",
  normalizeEntry: normalizeStableEntry,
  normalizeSubject: lower,
  sensitivity: "pii",
  aliases: [
    {
      key: "tether-username",
      kind: "plugin:tether-username",
      normalizeEntry: normalizeUsernameEntry,
      normalizeSubject: lower,
      authentication: "mutable",
      sensitivity: "pii",
    },
  ],
  isWildcardEntry: (entry) => normalizeTetherAllowEntry(entry) === "*",
  resolveEntryId: ({ entryIndex, fieldKey }) =>
    `tether-entry-${entryIndex + 1}:${fieldKey === "tether-username" ? "username" : "id"}`,
});

export function createTetherIngressSubject(message) {
  return {
    stableId: lower(message.sender_user_id),
    aliases: { "tether-username": message.sender_username ? `@${lower(message.sender_username)}` : undefined },
  };
}

// ---------- targets: a conversation id (32 hex) or @username ----------

const CONVERSATION_ID = /^[0-9a-f]{32}$/i;

export function normalizeTetherTarget(raw) {
  let value = String(raw ?? "").trim();
  if (!value) return undefined;
  if (value.toLowerCase().startsWith("tether:")) value = value.slice(7).trim();
  if (value.toLowerCase().startsWith("conversation:")) value = value.slice(13).trim();
  if (value.toLowerCase().startsWith("user:")) value = `@${value.slice(5).trim().replace(/^@/, "")}`;
  if (CONVERSATION_ID.test(value)) return value.toLowerCase();
  if (value.startsWith("@") && USERNAME.test(value)) return value.toLowerCase();
  return undefined;
}

export function looksLikeTetherTargetId(raw) {
  return normalizeTetherTarget(raw) !== undefined;
}

export function resolveTetherOutboundSessionRoute(params) {
  const target = normalizeTetherTarget(params.target);
  if (!target) return null;
  return buildChannelOutboundSessionRoute({
    cfg: params.cfg,
    agentId: params.agentId,
    channel: CHANNEL_ID,
    accountId: params.accountId,
    recipientSessionExact: "direct-alias",
    peer: { kind: "direct", id: target },
    chatType: "direct",
    from: `tether:${target}`,
    to: target,
  });
}

// ---------- sending ----------

export function sanitizeTetherText(text) {
  return sanitizeAssistantVisibleText(String(text ?? "")).trim();
}

async function resolveConversationId(client, target) {
  if (CONVERSATION_ID.test(target)) return target;
  const { conversation_id } = await client.request("dm", { username: target.replace(/^@/, "") });
  return conversation_id;
}

function receiptFor(messageId, conversationId, kind, replyToId) {
  return {
    messageId,
    target: { kind: "conversation", id: conversationId },
    receipt: createMessageReceiptFromOutboundResults({
      results: [{ channel: CHANNEL_ID, messageId, conversationId }],
      kind,
      ...(replyToId ? { replyToId } : {}),
    }),
  };
}

function recordOutbound(accountId) {
  getOptionalTetherRuntime()?.channel?.activity?.record?.({ channel: CHANNEL_ID, accountId, direction: "outbound" });
}

/** Send one text message (core chunks before calling this). */
export async function sendTetherText({ cfg, accountId, to, text, replyToId, abortSignal, onPlatformSendDispatch }) {
  const config = requireRuntimeConfig(cfg, "Tether send");
  const account = resolveTetherAccount({ cfg: config, accountId });
  const client = clientFor(account);
  const target = normalizeTetherTarget(to);
  if (!target) throw new Error(`Invalid Tether target: ${to}`);
  const body = sanitizeTetherText(text);
  if (!body) throw new Error("Message must be non-empty for Tether sends");
  abortSignal?.throwIfAborted?.();
  const conversationId = await resolveConversationId(client, target);
  await onPlatformSendDispatch?.();
  abortSignal?.throwIfAborted?.();
  const { message_id } = await client.request("send", {
    conversation_id: conversationId,
    text: body,
    ...(replyToId ? { reply_to: replyToId } : {}),
  });
  recordOutbound(account.accountId);
  return receiptFor(message_id, conversationId, "text", replyToId);
}

/** Send a local file (path or file:// URL); remote URLs go as a link. */
export async function sendTetherMedia({ cfg, accountId, to, text, mediaUrl, replyToId, abortSignal, onPlatformSendDispatch }) {
  const url = String(mediaUrl ?? "").trim();
  let localPath = null;
  if (url.startsWith("file://")) localPath = decodeURIComponent(new URL(url).pathname);
  else if (url.startsWith("/")) localPath = url;
  if (!localPath) {
    const combined = [sanitizeTetherText(text), url ? `Attachment: ${url}` : ""].filter(Boolean).join("\n\n");
    return await sendTetherText({ cfg, accountId, to, text: combined, replyToId, abortSignal, onPlatformSendDispatch });
  }
  const config = requireRuntimeConfig(cfg, "Tether send");
  const account = resolveTetherAccount({ cfg: config, accountId });
  const client = clientFor(account);
  const target = normalizeTetherTarget(to);
  if (!target) throw new Error(`Invalid Tether target: ${to}`);
  const conversationId = await resolveConversationId(client, target);
  await onPlatformSendDispatch?.();
  abortSignal?.throwIfAborted?.();
  const caption = sanitizeTetherText(text);
  const { message_id } = await client.request(
    "send_file",
    { conversation_id: conversationId, path: localPath, ...(caption ? { caption } : {}) },
    180_000,
  );
  recordOutbound(account.accountId);
  return receiptFor(message_id, conversationId, "media", replyToId);
}

/** Find the DM conversation with a user id, for pairing notices. */
export async function findDmWithUser(client, userId) {
  const wanted = lower(userId);
  const chats = await client.request("chats.list");
  const match = chats.find(
    (chat) => chat.kind === "dm" && chat.members.some((member) => lower(member.user_id) === wanted),
  );
  return match?.id;
}
