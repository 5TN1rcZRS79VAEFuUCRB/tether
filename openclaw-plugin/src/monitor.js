// Inbound: Tether messages from `tether-cli rpc` notifications -> OpenClaw turns.
// Modeled on the official IRC channel's monitor (durable ingress queue,
// shared ingress resolver for DM policy/pairing, core inbound dispatch).

import { channelReadyPatch } from "openclaw/plugin-sdk/gateway-runtime";
import { createChannelPairingController } from "openclaw/plugin-sdk/channel-pairing";
import {
  bindIngressLifecycleToReplyOptions,
  createChannelIngressError,
  createChannelIngressMonitor,
} from "openclaw/plugin-sdk/channel-outbound";
import { createChannelInboundEnvelopeBuilderAsync, logInboundDrop } from "openclaw/plugin-sdk/channel-inbound";
import { resolveLoggerBackedRuntime } from "openclaw/plugin-sdk/extension-shared";
import { deliverFormattedTextWithAttachments } from "openclaw/plugin-sdk/reply-payload";
import { resolveAgentRoute } from "openclaw/plugin-sdk/routing";
import { getTetherRuntime } from "./runtime.js";
import {
  CHANNEL_ID,
  clientFor,
  releaseClientFor,
  createTetherIngressSubject,
  resolveTetherAccount,
  sanitizeTetherText,
  tetherIngressIdentity,
} from "./shared.js";

const PAYLOAD_VERSION = 1;
const TetherIngressPayloadError = createChannelIngressError("TetherIngressPayloadError");

function decodePayload(payload, claimedId) {
  if (
    !payload ||
    typeof payload !== "object" ||
    typeof payload.id !== "string" ||
    typeof payload.conversation_id !== "string" ||
    typeof payload.sender_user_id !== "string" ||
    !payload.body ||
    typeof payload.body !== "object"
  ) {
    throw new TetherIngressPayloadError(`Tether ingress row ${claimedId} has invalid metadata.`);
  }
  const { version: _version, ...message } = payload;
  return { version: payload.version, body: message };
}

/** The text an agent should see for a message, or "" to ignore it. */
function inboundText(message) {
  const body = message.body;
  if (body.type === "text") return String(body.text ?? "").trim();
  if (body.type === "attachment") {
    const kind = body.voice ? "voice message" : "file";
    const caption = body.caption ? ` ${String(body.caption).trim()}` : "";
    return `[${kind}: ${body.name} (${body.mime}, ${body.size} bytes)]${caption}`.trim();
  }
  return "";
}

export async function monitorTetherProvider(opts) {
  const core = getTetherRuntime();
  const cfg = opts.config ?? core.config.current();
  const account = resolveTetherAccount({ cfg, accountId: opts.accountId });
  const runtime = resolveLoggerBackedRuntime(opts.runtime, core.logging.getChildLogger());
  const logger = core.logging.getChildLogger({ channel: CHANNEL_ID, accountId: account.accountId });
  if (!account.configured) {
    throw new Error("Tether is not configured (need channels.tether.cliPath and channels.tether.dataDir).");
  }
  const client = clientFor(account);
  let stopped = false;
  let myUserId = null;

  const typingEnabled = account.config.typingIndicator !== false;

  const dispatch = async (message, lifecycle) => {
    if (stopped) return { kind: "failed-retryable", error: new Error("Tether monitor stopped before dispatch.") };
    if (message.outgoing || (myUserId && message.sender_user_id === myUserId)) return { kind: "completed" };
    if (message.conversation_kind === "group") {
      logInboundDrop({
        log: (line) => runtime.log?.(line),
        channel: CHANNEL_ID,
        reason: "group chats are not supported yet",
        onceKey: JSON.stringify([account.accountId, message.conversation_id]),
      });
      return { kind: "completed" };
    }
    const rawBody = inboundText(message);
    if (!rawBody) return { kind: "completed" };
    if (lifecycle?.abortSignal.aborted) return { kind: "failed-retryable", error: lifecycle.abortSignal.reason };

    opts.statusSink?.({ lastInboundAt: Date.now() });
    const conversationId = message.conversation_id;
    const senderId = String(message.sender_user_id).toLowerCase();
    const senderName = message.sender_username && message.sender_username !== "someone" ? message.sender_username : undefined;
    const senderDisplay = senderName ? `@${senderName}` : senderId;

    const ensureAccepted = async () => {
      if (message.conversation_state === "request") {
        await client.request("accept", { conversation_id: conversationId });
        message.conversation_state = "active";
      }
    };
    const sendReplyText = async (text, replyTo) => {
      const body = sanitizeTetherText(text);
      if (!body) return;
      await ensureAccepted();
      await client.request("send", {
        conversation_id: conversationId,
        text: body,
        ...(replyTo ? { reply_to: replyTo } : {}),
      });
      opts.statusSink?.({ lastOutboundAt: Date.now() });
      core.channel.activity.record({ channel: CHANNEL_ID, accountId: account.accountId, direction: "outbound" });
    };

    const pairing = createChannelPairingController({ core, channel: CHANNEL_ID, accountId: account.accountId });
    const dmPolicy = account.config.dmPolicy ?? "pairing";
    const route = resolveAgentRoute({
      cfg,
      channel: CHANNEL_ID,
      accountId: account.accountId,
      peer: { kind: "direct", id: conversationId },
    });
    const allowTextCommands = core.channel.commands.shouldHandleTextCommands({ cfg, surface: CHANNEL_ID });
    const hasControlCommand = core.channel.text.hasControlCommand(rawBody, cfg);
    const access = await core.channel.inbound.ingress
      .createResolver({
        channelId: CHANNEL_ID,
        accountId: account.accountId,
        identity: tetherIngressIdentity,
        cfg,
        readStoreAllowFrom: async () => await pairing.readAllowFromStore(),
      })
      .message({
        subject: createTetherIngressSubject(message),
        conversation: { kind: "direct", id: conversationId },
        contextBinding: {
          agentId: route.agentId,
          sessionKey: route.sessionKey,
          messageId: message.id,
          inboundEventKind: "user_request",
        },
        route: [],
        dmPolicy,
        groupPolicy: "disabled",
        policy: {
          groupAllowFromFallbackToAllowFrom: false,
          mutableIdentifierMatching: "disabled",
          activation: { requireMention: false, allowTextCommands },
        },
        allowFrom: account.config.allowFrom,
        groupAllowFrom: [],
        command: { allowTextCommands, hasControlCommand },
      });

    if (access.ingress.admission === "pairing-required") {
      await pairing.issueChallenge({
        senderId,
        senderIdLine: `Your Tether user id: ${senderId}${senderName ? ` (@${senderName})` : ""}`,
        meta: { name: senderName },
        sendPairingReply: async (text) => await sendReplyText(text),
        onReplyError: (err) => runtime.error?.(`tether: pairing reply failed for ${senderDisplay}: ${String(err)}`),
      });
      runtime.log?.(`tether: pairing challenge for ${senderDisplay} (dmPolicy=${dmPolicy})`);
      return { kind: "completed" };
    }
    if (access.ingress.admission !== "dispatch") {
      runtime.log?.(`tether: drop DM sender ${senderDisplay} (dmPolicy=${dmPolicy})`);
      return { kind: "completed" };
    }
    if (lifecycle?.abortSignal.aborted) return { kind: "failed-retryable", error: lifecycle.abortSignal.reason };

    await ensureAccepted();
    client.request("mark_read", { conversation_id: conversationId }).catch(() => {});

    let typingTimer = null;
    const stopTyping = () => {
      if (typingTimer) clearInterval(typingTimer);
      typingTimer = null;
    };
    if (typingEnabled) {
      const ping = () => client.request("typing", { conversation_id: conversationId, typing: true }).catch(() => {});
      ping();
      typingTimer = setInterval(ping, 4000);
      typingTimer.unref?.();
    }

    const body = (await createChannelInboundEnvelopeBuilderAsync({ cfg, route }))({
      channel: "Tether",
      from: senderDisplay,
      timestamp: message.received_at,
      body: rawBody,
    });
    const ctxPayload = core.channel.inbound.buildContext({
      channelIngress: access,
      channel: CHANNEL_ID,
      accountId: route.accountId,
      messageId: message.id,
      timestamp: message.received_at,
      from: `tether:${senderId}`,
      sender: { id: senderId, name: senderName },
      conversation: { kind: "direct", id: conversationId, label: senderDisplay },
      route: {
        agentId: route.agentId,
        dmScope: route.dmScope,
        accountId: route.accountId,
        routeSessionKey: route.sessionKey,
      },
      reply: {
        to: `tether:${conversationId}`,
        originatingTo: `tether:${conversationId}`,
        ...(message.reply?.message_id ? { replyToId: message.reply.message_id } : {}),
      },
      ...(message.reply?.preview
        ? {
            supplemental: {
              quote: { text: message.reply.preview, senderName: message.reply.sender_username || undefined },
            },
          }
        : {}),
      message: { body, bodyForAgent: rawBody, rawBody, commandBody: rawBody },
      access: {
        commands: { authorized: access.commandAccess.authorized },
        mentions: { canDetectMention: false, wasMentioned: false },
      },
    });

    try {
      await core.channel.inbound.dispatch({
        cfg,
        channel: CHANNEL_ID,
        accountId: account.accountId,
        route: { agentId: route.agentId, sessionKey: route.sessionKey },
        ctxPayload,
        delivery: {
          deliver: async (payload) => {
            stopTyping();
            await deliverFormattedTextWithAttachments({
              payload: { ...payload, text: sanitizeTetherText(payload.text ?? "") },
              send: async ({ text }) => await sendReplyText(text),
            });
          },
          onError: (err, info) => runtime.error?.(`tether ${info.kind} reply failed: ${String(err)}`),
        },
        replyPipeline: {},
        replyOptions: { ...bindIngressLifecycleToReplyOptions(lifecycle) },
        record: { onRecordError: (err) => runtime.error?.(`tether: failed updating session meta: ${String(err)}`) },
      });
    } finally {
      stopTyping();
      if (typingEnabled) client.request("typing", { conversation_id: conversationId, typing: false }).catch(() => {});
    }
  };

  const monitor = createChannelIngressMonitor({
    queue: () => core.state.openChannelIngressQueue({ accountId: account.accountId }),
    inspect: (raw) => ({ eventId: `tether:${raw.body.id}`, laneKey: `direct:${raw.body.conversation_id}` }),
    payload: {
      version: PAYLOAD_VERSION,
      serialize: (raw) => raw.body,
      deserialize: (body) => ({ body }),
      encode: ({ body }) => ({ version: PAYLOAD_VERSION, ...body }),
      decode: (payload, { claim }) => decodePayload(payload, claim.id),
      createClaimError: (_kind, claim) =>
        new TetherIngressPayloadError(`Tether ingress row ${claim.id} has invalid metadata.`),
    },
    deliver: (raw, lifecycle) => dispatch(raw.body, lifecycle),
    pollIntervalMs: 1000,
    retention: { completedMaxEntries: 1000, failedMaxEntries: 1000 },
    drain: {
      resolveNonRetryableFailure: (error) =>
        error instanceof TetherIngressPayloadError ? { reason: "invalid-event", message: error.message } : null,
      onLog: (line) => runtime.log?.(`tether ${line}`),
    },
    createStoppedError: () => new Error("Tether ingress is stopped."),
    onError: (error) => runtime.error?.(`tether ingress drain failed: ${String(error)}`),
  });

  const offMessage = client.onMessage((message) => {
    if (stopped || message.outgoing) return;
    core.channel.activity.record({ channel: CHANNEL_ID, accountId: account.accountId, direction: "inbound", at: Date.now() });
    monitor.admit({ body: message }, { receivedAt: Date.now() }).catch((error) => {
      runtime.error?.(`tether: could not queue message ${message.id}: ${String(error)}`);
    });
  });
  const offState = client.onState((state) => {
    if (stopped) return;
    if (state.connected) {
      myUserId = state.account?.user_id ?? myUserId;
      opts.statusSink?.(channelReadyPatch());
    } else {
      opts.statusSink?.({ connected: false, lifecycle: "recovering", lastError: state.error });
    }
  });

  try {
    const me = await client.start();
    myUserId = me.user_id;
    monitor.start();
    await client.subscribe();
    opts.statusSink?.(channelReadyPatch());
    logger.info(`[${account.accountId}] Tether connected as @${me.username} on ${me.server}`);
  } catch (error) {
    offMessage();
    offState();
    await monitor.stop();
    throw error;
  }

  let stopTask;
  return {
    stop: () => {
      stopTask ??= (async () => {
        stopped = true;
        offMessage();
        offState();
        await client.unsubscribe();
        await monitor.stop();
        // A config change may point at another device; start fresh next time.
        releaseClientFor(account);
      })();
      return stopTask;
    },
  };
}
