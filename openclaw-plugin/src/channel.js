import { describeAccountSnapshot } from "openclaw/plugin-sdk/account-helpers";
import { DEFAULT_ACCOUNT_ID } from "openclaw/plugin-sdk/account-id";
import { formatNormalizedAllowFromEntries } from "openclaw/plugin-sdk/allow-from";
import {
  adaptScopedAccountAccessor,
  createScopedChannelConfigAdapter,
  createScopedDmSecurityResolver,
} from "openclaw/plugin-sdk/channel-config-helpers";
import { createChatChannelPlugin } from "openclaw/plugin-sdk/channel-core";
import { identityEntryAuthenticationClassifier } from "openclaw/plugin-sdk/channel-ingress-runtime";
import {
  createAccountStatusSink,
  defineChannelMessageAdapter,
  runPassiveAccountLifecycle,
} from "openclaw/plugin-sdk/channel-outbound";
import { attachChannelToResult } from "openclaw/plugin-sdk/channel-send-result";
import { PAIRING_APPROVED_MESSAGE } from "openclaw/plugin-sdk/channel-status";
import {
  buildProbeChannelStatusSummary,
  createComputedAccountStatusAdapter,
  createDefaultChannelRuntimeState,
} from "openclaw/plugin-sdk/status-helpers";
import { chunkTextForOutbound } from "openclaw/plugin-sdk/text-chunking";
import {
  CHANNEL_ID,
  DEFAULT_TEXT_CHUNK_LIMIT,
  clientFor,
  findDmWithUser,
  listTetherAccountIds,
  looksLikeTetherTargetId,
  normalizeTetherAllowEntry,
  normalizeTetherTarget,
  resolveTetherAccount,
  resolveTetherOutboundSessionRoute,
  sanitizeTetherText,
  sendTetherMedia,
  sendTetherText,
  tetherAccountDetails,
  tetherIngressIdentity,
} from "./shared.js";

const meta = {
  id: CHANNEL_ID,
  label: "Tether",
  selectionLabel: "Tether (tether-cli rpc)",
  detailLabel: "Tether",
  blurb: "end-to-end encrypted Tether chats through a bot device.",
  order: 90,
  docsPath: "/channels/tether",
  docsLabel: "tether",
  markdownCapable: false,
};

const sendText = (ctx) =>
  sendTetherText({
    cfg: ctx.cfg,
    accountId: ctx.accountId ?? undefined,
    to: ctx.to,
    text: ctx.text,
    replyToId: ctx.replyToId ?? undefined,
    abortSignal: ctx.abortSignal ?? ctx.signal,
    onPlatformSendDispatch: ctx.onPlatformSendDispatch,
  });

const sendMedia = (ctx) =>
  sendTetherMedia({
    cfg: ctx.cfg,
    accountId: ctx.accountId ?? undefined,
    to: ctx.to,
    text: ctx.text,
    mediaUrl: ctx.mediaUrl,
    replyToId: ctx.replyToId ?? undefined,
    abortSignal: ctx.abortSignal ?? ctx.signal,
    onPlatformSendDispatch: ctx.onPlatformSendDispatch,
  });

const tetherMessageAdapter = defineChannelMessageAdapter({
  id: CHANNEL_ID,
  durableFinal: { capabilities: { text: true, media: true, replyTo: true } },
  send: { text: sendText, media: sendMedia },
});

const tetherConfigAdapter = createScopedChannelConfigAdapter({
  sectionKey: CHANNEL_ID,
  listAccountIds: listTetherAccountIds,
  resolveAccount: adaptScopedAccountAccessor(resolveTetherAccount),
  defaultAccountId: () => DEFAULT_ACCOUNT_ID,
  clearBaseFields: ["name", "cliPath", "dataDir"],
  resolveAllowFrom: (account) => account.config.allowFrom,
  formatAllowFrom: (allowFrom) =>
    formatNormalizedAllowFromEntries({ allowFrom, normalizeEntry: normalizeTetherAllowEntry }),
  resolveDefaultTo: (account) => account.config.defaultTo,
});

const resolveTetherDmPolicy = createScopedDmSecurityResolver({
  channelKey: CHANNEL_ID,
  resolvePolicy: (account) => account.config.dmPolicy,
  resolveAllowFrom: (account) => account.config.allowFrom,
  policyPathSuffix: "dmPolicy",
  classifyEntryAuthentication: identityEntryAuthenticationClassifier(tetherIngressIdentity),
  normalizeEntry: (raw) => normalizeTetherAllowEntry(raw),
});

async function probeTether(cfg, { accountId, timeoutMs }) {
  const account = resolveTetherAccount({ cfg, accountId });
  if (!account.configured) return { ok: false, error: "not configured" };
  try {
    const client = clientFor(account);
    await client.start();
    const me = await client.call("whoami", {}, Math.min(timeoutMs ?? 10_000, 15_000));
    return { ok: true, username: me.username, server: me.server };
  } catch (error) {
    return { ok: false, error: error instanceof Error ? error.message : String(error) };
  }
}

export const tetherPlugin = createChatChannelPlugin({
  base: {
    id: CHANNEL_ID,
    meta: { ...meta, quickstartAllowFrom: true },
    capabilities: { chatTypes: ["direct"], media: true, blockStreaming: false },
    reload: { configPrefixes: ["channels.tether"], accountScopedRestart: true },
    config: {
      ...tetherConfigAdapter,
      isConfigured: (account) => account.configured,
      inspectAccount: (cfg) => {
        const account = resolveTetherAccount({ cfg });
        return { enabled: account.enabled, configured: account.configured, tokenStatus: "not_applicable" };
      },
      describeAccount: (account) =>
        describeAccountSnapshot({ account, configured: account.configured, extra: tetherAccountDetails(account) }),
    },
    messaging: {
      targetPrefixes: [CHANNEL_ID],
      normalizeTarget: normalizeTetherTarget,
      inferTargetChatType: ({ to }) => (normalizeTetherTarget(to) ? "direct" : undefined),
      resolveOutboundSessionRoute: resolveTetherOutboundSessionRoute,
      targetResolver: { looksLikeId: looksLikeTetherTargetId, hint: "<conversation-id|@username>" },
    },
    message: tetherMessageAdapter,
    status: createComputedAccountStatusAdapter({
      defaultRuntime: createDefaultChannelRuntimeState(DEFAULT_ACCOUNT_ID),
      buildChannelSummary: ({ account, snapshot }) => ({
        ...buildProbeChannelStatusSummary(snapshot),
        dataDir: account.dataDir,
      }),
      probeAccount: async ({ cfg, account, timeoutMs }) =>
        probeTether(cfg, { accountId: account.accountId, timeoutMs }),
      resolveAccountSnapshot: ({ account }) => ({
        accountId: account.accountId,
        name: account.name,
        enabled: account.enabled,
        configured: account.configured,
        extra: tetherAccountDetails(account),
      }),
    }),
    gateway: {
      startAccount: async (ctx) => {
        const account = ctx.account;
        const statusSink = createAccountStatusSink(ctx);
        if (!account.configured) {
          throw new Error("Tether is not configured (need channels.tether.cliPath and channels.tether.dataDir).");
        }
        ctx.log?.info?.(`[${account.accountId}] starting Tether provider (${account.dataDir})`);
        const { monitorTetherProvider } = await import("./monitor.js");
        await runPassiveAccountLifecycle({
          abortSignal: ctx.abortSignal,
          start: async () =>
            await monitorTetherProvider({
              accountId: account.accountId,
              config: ctx.cfg,
              runtime: ctx.runtime,
              abortSignal: ctx.abortSignal,
              statusSink,
            }),
          stop: async (monitor) => {
            await monitor.stop();
          },
        });
      },
    },
  },
  pairing: {
    text: {
      idLabel: "tetherUserId",
      message: PAIRING_APPROVED_MESSAGE,
      normalizeAllowEntry: (entry) => normalizeTetherAllowEntry(entry),
      notify: async ({ cfg, id, message, accountId }) => {
        const account = resolveTetherAccount({ cfg, accountId });
        const client = clientFor(account);
        const conversationId = await findDmWithUser(client, normalizeTetherAllowEntry(id));
        if (!conversationId) throw new Error(`No Tether conversation with user ${id}`);
        await client.request("send", { conversation_id: conversationId, text: sanitizeTetherText(message) });
      },
    },
  },
  security: { resolveDmPolicy: resolveTetherDmPolicy },
  threading: { topLevelReplyToMode: "off" },
  outbound: {
    base: {
      deliveryMode: "direct",
      chunker: chunkTextForOutbound,
      chunkerMode: "markdown",
      textChunkLimit: DEFAULT_TEXT_CHUNK_LIMIT,
      sanitizeText: ({ text }) => sanitizeTetherText(text),
    },
    attachedResults: {
      channel: CHANNEL_ID,
      sendText: async ({ onDeliveryResult: _ignored, ...ctx }) => attachChannelToResult(CHANNEL_ID, await sendText(ctx)),
      sendMedia: async ({ onDeliveryResult: _ignored, ...ctx }) =>
        attachChannelToResult(CHANNEL_ID, await sendMedia(ctx)),
    },
  },
});
