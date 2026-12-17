/**
 * DevClean Offline Ed25519 License Auto-Issuer (Cloudflare Worker)
 *
 * Compatible byte-for-byte with `crates/core/src/license.rs`:
 *   Key format: `DEVCLEAN-<HEX_JSON_PAYLOAD>.<HEX_ED25519_SIG>`
 *
 * Supported payment webhooks:
 *   - POST /webhooks/creem    (Creem MoR `checkout.completed`, HMAC-SHA256 verified)
 *   - POST /webhooks/gumroad  (Gumroad Ping form webhook, seller_id verified)
 *   - POST /webhooks/afdian   (Afdian domestic webhook, token verified)
 */

export interface Env {
  ED25519_SECRET_KEY: string;
  RESEND_API_KEY: string;
  FROM_EMAIL: string;
  PRO_VALID_DAYS?: string;
  PRO_MAX_DEVICES?: string;
  TEAM_MAX_DEVICES?: string;
  CREEM_WEBHOOK_SECRET?: string;
  CREEM_ALLOWED_PRODUCT_IDS?: string;
  GUMROAD_SELLER_ID?: string;
  AFDIAN_WEBHOOK_TOKEN?: string;
}

interface LicensePayload {
  tier: 'pro' | 'team';
  holder: string;
  max_devices: number;
  expires_at: string | null;
}

// Fixed 16-byte ASN.1 PKCS#8 prefix for a raw 32-byte Ed25519 seed (RFC 8410).
const ED25519_PKCS8_PREFIX = new Uint8Array([
  0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06,
  0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
]);

function hexToBytes(hex: string): Uint8Array {
  const clean = hex.trim();
  if (clean.length % 2 !== 0) throw new Error('invalid hex length');
  const out = new Uint8Array(clean.length / 2);
  for (let i = 0; i < out.length; i++) {
    out[i] = parseInt(clean.slice(i * 2, i * 2 + 2), 16);
  }
  return out;
}

function bytesToHex(bytes: Uint8Array): string {
  return Array.from(bytes)
    .map((b) => b.toString(16).padStart(2, '0'))
    .join('');
}

function timingSafeEqual(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) {
    diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  }
  return diff === 0;
}

/** Sign a DevClean LicensePayload using native Web Crypto Ed25519. */
export async function signDevCleanLicense(
  payload: LicensePayload,
  secretHex: string,
): Promise<string> {
  if (!secretHex) {
    throw new Error('Missing ED25519_SECRET_KEY secret (run `npx wrangler secret put ED25519_SECRET_KEY`)');
  }
  const seed = hexToBytes(secretHex);
  if (seed.length !== 32) {
    throw new Error('ED25519_SECRET_KEY must be 32 bytes (64 hex chars)');
  }
  const pkcs8 = new Uint8Array(ED25519_PKCS8_PREFIX.length + 32);
  pkcs8.set(ED25519_PKCS8_PREFIX, 0);
  pkcs8.set(seed, ED25519_PKCS8_PREFIX.length);

  const key = await crypto.subtle.importKey(
    'pkcs8',
    pkcs8,
    { name: 'Ed25519' },
    false,
    ['sign'],
  );

  const payloadBytes = new TextEncoder().encode(JSON.stringify(payload));
  const sigBuf = await crypto.subtle.sign('Ed25519', key, payloadBytes);
  const sigBytes = new Uint8Array(sigBuf);

  return `DEVCLEAN-${bytesToHex(payloadBytes)}.${bytesToHex(sigBytes)}`;
}

async function verifyHmacSha256Hex(
  rawBody: string,
  secret: string,
  expectedHex: string,
): Promise<boolean> {
  const enc = new TextEncoder();
  const key = await crypto.subtle.importKey(
    'raw',
    enc.encode(secret),
    { name: 'HMAC', hash: 'SHA-256' },
    false,
    ['sign'],
  );
  const mac = await crypto.subtle.sign('HMAC', key, enc.encode(rawBody));
  const actualHex = bytesToHex(new Uint8Array(mac));
  return timingSafeEqual(actualHex.toLowerCase(), expectedHex.trim().toLowerCase());
}

function buildPayload(env: Env, email: string, tier: 'pro' | 'team'): LicensePayload {
  const validDays = Number(env.PRO_VALID_DAYS ?? '365');
  const maxDevices =
    tier === 'team'
      ? Number(env.TEAM_MAX_DEVICES ?? '10')
      : Number(env.PRO_MAX_DEVICES ?? '3');
  const expiresAt =
    validDays > 0
      ? new Date(Date.now() + validDays * 86_400_000).toISOString()
      : null;

  return {
    tier,
    holder: email.trim(),
    max_devices: maxDevices,
    expires_at: expiresAt,
  };
}

function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

export function renderLicenseEmail(params: {
  licenseKey: string;
  orderId: string;
  tier: 'pro' | 'team';
  maxDevices: number;
  expiresAt: string | null;
}): { subject: string; text: string; html: string } {
  const { licenseKey, orderId, tier, maxDevices, expiresAt } = params;
  const tierLabel = tier === 'team' ? 'Team' : 'Pro';
  const updatesUntil = expiresAt ? expiresAt.slice(0, 10) : 'Lifetime';
  const cliCmd = `devclean license activate "${licenseKey}"`;

  const subject = `Your DevClean ${tierLabel} Offline License Key`;

  const text = [
    `DevClean ${tierLabel} — Offline Ed25519 License Key`,
    '==================================================',
    '',
    `Thank you for supporting DevClean (${tierLabel})!`,
    '',
    `Plan:           DevClean ${tierLabel}`,
    `Order ID:       ${orderId}`,
    `Devices:        Up to ${maxDevices} devices (Windows + macOS)`,
    `Updates Until:  ${updatesUntil} (older versions remain usable forever)`,
    '',
    'YOUR 100% OFFLINE LICENSE KEY',
    '-----------------------------',
    licenseKey,
    '',
    'HOW TO ACTIVATE (ZERO LOGIN, ZERO INTERNET REQUIRED)',
    '----------------------------------------------------',
    '1. Download DevClean: https://github.com/paulloo/devclean/releases',
    '2. Open DevClean -> Click "Settings" (bottom-left) -> Paste key under "Pro / Team Offline License" -> Click "Activate".',
    '   (In Chinese UI: 设置 -> Pro / Team 离线授权 -> 激活)',
    '',
    'Or activate via CLI:',
    `   ${cliCmd}`,
    '',
    '14-day no-questions-asked refund: simply reply to this email with your Order ID.',
    'Privacy note: License verification runs 100% offline via Ed25519 — zero telemetry or phone-home.',
  ].join('\n');

  const safeOrder = escapeHtml(orderId);
  const safeKey = escapeHtml(licenseKey);
  const safeCli = escapeHtml(cliCmd);
  const safeTier = escapeHtml(tierLabel);
  const safeUpdates = escapeHtml(updatesUntil);

  const html = `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <meta name="color-scheme" content="dark" />
  <title>${escapeHtml(subject)}</title>
</head>
<body style="margin:0;padding:0;background-color:#0B0D10;color:#F4F6F8;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,'Helvetica Neue',Arial,sans-serif;-webkit-font-smoothing:antialiased;">
  <table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="background-color:#0B0D10;padding:32px 16px;">
    <tr>
      <td align="center">
        <table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="max-width:600px;width:100%;background-color:#12161C;border:1px solid #232A35;border-radius:14px;overflow:hidden;">
          <!-- Top Emerald Precision Accent Bar -->
          <tr>
            <td style="height:4px;background-color:#10B981;font-size:0;line-height:0;">&nbsp;</td>
          </tr>

          <!-- Header -->
          <tr>
            <td style="padding:28px 32px 20px 32px;border-bottom:1px solid #1E242E;">
              <table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0">
                <tr>
                  <td style="vertical-align:middle;">
                    <span style="display:inline-block;font-size:22px;font-weight:700;letter-spacing:-0.03em;color:#F4F6F8;">Dev<span style="color:#10B981;">Clean</span></span>
                    <span style="display:inline-block;margin-left:10px;padding:3px 9px;border-radius:999px;background-color:#0D2E24;border:1px solid #14533F;color:#34D399;font-family:'SFMono-Regular',Consolas,'Liberation Mono',Menlo,monospace;font-size:11px;font-weight:600;letter-spacing:0.06em;vertical-align:middle;">${safeTier.toUpperCase()}</span>
                  </td>
                  <td align="right" style="vertical-align:middle;font-family:'SFMono-Regular',Consolas,Menlo,monospace;font-size:11px;color:#8B95A5;letter-spacing:0.04em;">
                    ED25519 OFFLINE LICENSE
                  </td>
                </tr>
              </table>
              <p style="margin:14px 0 0 0;font-size:15px;line-height:1.6;color:#D1D7E0;">
                Thank you for supporting <strong style="color:#F4F6F8;">DevClean ${safeTier}</strong>. Your offline cryptographic license key is ready below — zero account login, zero phone-home.
              </p>
            </td>
          </tr>

          <!-- Order Metadata Grid -->
          <tr>
            <td style="padding:20px 32px 0 32px;">
              <table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="background-color:#0E1217;border:1px solid #1E242E;border-radius:10px;">
                <tr>
                  <td style="padding:12px 16px;border-bottom:1px solid #1A2029;width:50%;">
                    <div style="font-size:11px;text-transform:uppercase;letter-spacing:0.06em;color:#8B95A5;margin-bottom:4px;">Order ID</div>
                    <div style="font-family:'SFMono-Regular',Consolas,Menlo,monospace;font-size:12px;color:#F4F6F8;word-break:break-all;">${safeOrder}</div>
                  </td>
                  <td style="padding:12px 16px;border-bottom:1px solid #1A2029;border-left:1px solid #1A2029;width:50%;">
                    <div style="font-size:11px;text-transform:uppercase;letter-spacing:0.06em;color:#8B95A5;margin-bottom:4px;">Plan &amp; Devices</div>
                    <div style="font-family:'SFMono-Regular',Consolas,Menlo,monospace;font-size:12px;color:#34D399;">${safeTier} &middot; Up to ${maxDevices} devices</div>
                  </td>
                </tr>
                <tr>
                  <td colspan="2" style="padding:10px 16px;">
                    <span style="font-size:11px;text-transform:uppercase;letter-spacing:0.06em;color:#8B95A5;">Updates Included Until: </span>
                    <span style="font-family:'SFMono-Regular',Consolas,Menlo,monospace;font-size:12px;color:#F4F6F8;">${safeUpdates}</span>
                    <span style="font-size:11px;color:#8B95A5;"> (versions released before this date work forever)</span>
                  </td>
                </tr>
              </table>
            </td>
          </tr>

          <!-- License Key Box -->
          <tr>
            <td style="padding:20px 32px 0 32px;">
              <div style="font-size:11px;font-weight:600;text-transform:uppercase;letter-spacing:0.08em;color:#34D399;margin-bottom:8px;">
                Your 100% Offline Ed25519 License Key
              </div>
              <div style="background-color:#080A0D;border:1px solid #14533F;border-radius:10px;padding:16px 18px;">
                <code style="display:block;font-family:'SFMono-Regular',Consolas,'Liberation Mono',Menlo,monospace;font-size:12px;line-height:1.65;color:#F4F6F8;word-break:break-all;user-select:all;-webkit-user-select:all;">${safeKey}</code>
              </div>
              <div style="margin-top:6px;font-size:11px;color:#8B95A5;">
                Tip: Triple-click inside the box above to select the entire key in one click.
              </div>
            </td>
          </tr>

          <!-- Activation Steps -->
          <tr>
            <td style="padding:24px 32px 0 32px;">
              <div style="font-size:13px;font-weight:600;color:#F4F6F8;margin-bottom:12px;">
                How to Activate (Zero Login Required)
              </div>
              <table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="font-size:13px;line-height:1.6;color:#C5CDD9;">
                <tr>
                  <td style="padding:0 0 8px 0;vertical-align:top;width:24px;color:#10B981;font-family:'SFMono-Regular',Consolas,Menlo,monospace;font-weight:700;">1.</td>
                  <td style="padding:0 0 8px 0;">
                    Download the latest release for Windows or macOS from GitHub Releases.
                  </td>
                </tr>
                <tr>
                  <td style="padding:0 0 12px 0;vertical-align:top;width:24px;color:#10B981;font-family:'SFMono-Regular',Consolas,Menlo,monospace;font-weight:700;">2.</td>
                  <td style="padding:0 0 12px 0;">
                    Open DevClean &rarr; click <strong style="color:#F4F6F8;">Settings</strong> (bottom-left) &rarr; paste your key under <strong style="color:#F4F6F8;">Pro / Team Offline License</strong> &rarr; click <strong style="color:#F4F6F8;">Activate</strong>.
                    <div style="font-size:11.5px;color:#8B95A5;margin-top:2px;">中文界面：左下角「设置」&rarr;「Pro / Team 离线授权」&rarr; 粘贴授权码并点击「激活」</div>
                  </td>
                </tr>
              </table>

              <div style="font-size:11px;text-transform:uppercase;letter-spacing:0.06em;color:#8B95A5;margin:4px 0 6px 0;">Or activate via CLI</div>
              <div style="background-color:#080A0D;border:1px solid #1E242E;border-radius:8px;padding:12px 14px;">
                <code style="display:block;font-family:'SFMono-Regular',Consolas,Menlo,monospace;font-size:11.5px;line-height:1.55;color:#A7F3D0;word-break:break-all;user-select:all;-webkit-user-select:all;">${safeCli}</code>
              </div>
            </td>
          </tr>

          <!-- What's Unlocked + CTA -->
          <tr>
            <td style="padding:24px 32px 28px 32px;">
              <table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="background-color:#0E1217;border:1px solid #1E242E;border-radius:10px;padding:14px 16px;">
                <tr>
                  <td style="padding:14px 16px;">
                    <div style="font-size:12px;font-weight:600;color:#F4F6F8;margin-bottom:8px;">Unlocked in DevClean ${safeTier}</div>
                    <div style="font-size:12.5px;line-height:1.7;color:#B8C2D1;">
                      &bull; Custom directory lossless migration (ComfyUI, WeChat, custom model folders)<br />
                      &bull; Duplicate AI model weight full-path inspection &amp; quick folder reveal<br />
                      &bull; One-click SHA-256 audit log export (JSON) for compliance &amp; backups<br />
                      &bull; Up to ${maxDevices} devices on Windows + macOS with 100% offline verification
                    </div>
                  </td>
                </tr>
              </table>

              <div style="margin-top:22px;text-align:center;">
                <a href="https://github.com/paulloo/devclean/releases" target="_blank" rel="noopener noreferrer" style="display:inline-block;background-color:#10B981;color:#06130E;font-size:13px;font-weight:700;text-decoration:none;padding:11px 24px;border-radius:8px;letter-spacing:0.01em;">
                  Download Latest DevClean Release
                </a>
              </div>
            </td>
          </tr>

          <!-- Footer -->
          <tr>
            <td style="padding:18px 32px;background-color:#0E1217;border-top:1px solid #1E242E;font-size:11.5px;line-height:1.6;color:#8B95A5;">
              <div><strong style="color:#C5CDD9;">14-day no-questions-asked refund:</strong> reply directly to this email with your Order ID (<code style="color:#D1D7E0;font-family:'SFMono-Regular',Consolas,Menlo,monospace;">${safeOrder}</code>).</div>
              <div style="margin-top:6px;color:#555F70;">DevClean &middot; Safe Disk Governance for AI-Native Developers &middot; Zero Telemetry</div>
            </td>
          </tr>
        </table>
      </td>
    </tr>
  </table>
</body>
</html>`;

  return { subject, text, html };
}

async function sendLicenseEmail(
  env: Env,
  toEmail: string,
  licenseKey: string,
  orderId: string,
  payload: LicensePayload,
): Promise<void> {
  const { subject, text, html } = renderLicenseEmail({
    licenseKey,
    orderId,
    tier: payload.tier,
    maxDevices: payload.max_devices,
    expiresAt: payload.expires_at,
  });

  const res = await fetch('https://api.resend.com/emails', {
    method: 'POST',
    headers: {
      Authorization: `Bearer ${env.RESEND_API_KEY}`,
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({
      from: env.FROM_EMAIL,
      to: [toEmail],
      subject,
      text,
      html,
    }),
  });

  if (!res.ok) {
    const detail = await res.text();
    throw new Error(`Resend email failed (${res.status}): ${detail}`);
  }
}

const DEFAULT_CREEM_ALLOWED_PRODUCT_IDS = ['prod_4zOs57csNoe5ZKSpyUZq8R'];

function getAllowedCreemProductIds(env: Env): Set<string> {
  const configured = (env.CREEM_ALLOWED_PRODUCT_IDS ?? '')
    .split(',')
    .map((id) => id.trim())
    .filter(Boolean);
  return new Set(configured.length > 0 ? configured : DEFAULT_CREEM_ALLOWED_PRODUCT_IDS);
}

async function handleCreem(request: Request, env: Env): Promise<Response> {
  const rawBody = await request.text();
  if (env.CREEM_WEBHOOK_SECRET) {
    const sig = request.headers.get('creem-signature') ?? '';
    const ok = await verifyHmacSha256Hex(rawBody, env.CREEM_WEBHOOK_SECRET, sig);
    if (!ok) return new Response('Invalid signature', { status: 401 });
  }

  const evt = JSON.parse(rawBody) as {
    eventType?: string;
    object?: {
      id?: string;
      product_id?: string;
      customer?: { email?: string };
      product?: string | { id?: string; name?: string };
      order?: { product?: string };
    };
  };

  if (evt.eventType !== 'checkout.completed') {
    return Response.json({ ignored: true, eventType: evt.eventType });
  }

  const productObj =
    evt.object?.product && typeof evt.object.product === 'object'
      ? evt.object.product
      : undefined;
  const productId = (
    (typeof evt.object?.product === 'string'
      ? evt.object.product
      : productObj?.id) ??
    evt.object?.product_id ??
    evt.object?.order?.product ??
    ''
  ).trim();

  // Creem webhooks are store-wide: ignore checkouts for unrelated products.
  const allowedProductIds = getAllowedCreemProductIds(env);
  if (!productId || !allowedProductIds.has(productId)) {
    console.log('[creem] ignoring unrelated product', {
      productId: productId || null,
      orderId: evt.object?.id ?? null,
    });
    return Response.json({
      ignored: true,
      reason: 'unrelated product',
      productId: productId || null,
    });
  }

  const email = evt.object?.customer?.email?.trim();
  if (!email) return new Response('Missing customer email', { status: 400 });

  const productName = (productObj?.name ?? '').toLowerCase();
  const tier: 'pro' | 'team' = productName.includes('team') ? 'team' : 'pro';
  const orderId = evt.object?.id ?? 'creem-order';

  const payload = buildPayload(env, email, tier);
  const key = await signDevCleanLicense(payload, env.ED25519_SECRET_KEY);
  await sendLicenseEmail(env, email, key, orderId, payload);

  return Response.json({ ok: true, provider: 'creem', tier, productId });
}

async function handleGumroad(request: Request, env: Env): Promise<Response> {
  const form = await request.formData();
  const sellerId = String(form.get('seller_id') ?? '');
  const email = String(form.get('email') ?? '').trim();
  const isTest = String(form.get('test') ?? '').toLowerCase() === 'true';
  const productName = String(form.get('product_name') ?? '');
  const orderId = String(form.get('sale_id') ?? 'gumroad-sale');

  console.log('[gumroad] ping received', { sellerId, email, isTest, productName, orderId });

  if (env.GUMROAD_SELLER_ID && sellerId !== env.GUMROAD_SELLER_ID) {
    return new Response('Invalid seller_id', { status: 401 });
  }
  if (String(form.get('refunded') ?? '') === 'true') {
    return Response.json({ ignored: true, reason: 'refunded' });
  }
  // Gumroad Ping is account-wide: ignore sales of unrelated products in the same store.
  if (!isTest && !productName.toLowerCase().includes('devclean')) {
    return Response.json({ ignored: true, reason: 'unrelated product', productName });
  }
  if (!email) return new Response('Missing email', { status: 400 });

  const tier: 'pro' | 'team' = productName.toLowerCase().includes('team') ? 'team' : 'pro';
  const payload = buildPayload(env, email, tier);
  const key = await signDevCleanLicense(payload, env.ED25519_SECRET_KEY);

  try {
    await sendLicenseEmail(env, email, key, orderId, payload);
    return Response.json({ ok: true, provider: 'gumroad', tier, test: isTest, seller_id: sellerId });
  } catch (err) {
    const emailError = err instanceof Error ? err.message : String(err);
    console.error('[gumroad] email error:', emailError);
    // Allow Gumroad's "Send test ping" to succeed while surfacing the exact email issue in logs.
    if (isTest) {
      return Response.json({
        ok: true,
        provider: 'gumroad',
        test: true,
        seller_id: sellerId,
        license_signed: true,
        email_warning: emailError,
      });
    }
    throw err;
  }
}

async function handleAfdian(request: Request, env: Env, url: URL): Promise<Response> {
  if (env.AFDIAN_WEBHOOK_TOKEN) {
    const token = url.searchParams.get('token') ?? '';
    if (!timingSafeEqual(token, env.AFDIAN_WEBHOOK_TOKEN)) {
      return Response.json({ ec: 401, em: 'invalid token' }, { status: 401 });
    }
  }

  const body = (await request.json()) as {
    ec?: number;
    data?: {
      type?: string;
      order?: {
        out_trade_no?: string;
        plan_title?: string;
        remark?: string;
      };
    };
  };

  const order = body.data?.order;
  const remark = (order?.remark ?? '').trim();
  const emailMatch = remark.match(/[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,}/i);
  if (emailMatch) {
    const email = emailMatch[0];
    const plan = (order?.plan_title ?? '').toLowerCase();
    const tier: 'pro' | 'team' = plan.includes('team') ? 'team' : 'pro';
    const orderId = order?.out_trade_no ?? 'afdian-order';
    const payload = buildPayload(env, email, tier);
    const key = await signDevCleanLicense(payload, env.ED25519_SECRET_KEY);
    await sendLicenseEmail(env, email, key, orderId, payload);
  }

  // Afdian requires `{ "ec": 200, "em": "" }` to acknowledge receipt.
  return Response.json({ ec: 200, em: '' });
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    if (request.method === 'GET' && url.pathname === '/health') {
      return Response.json({ ok: true, service: 'devclean-license-worker' });
    }
    if (request.method !== 'POST') {
      return new Response('Method Not Allowed', { status: 405 });
    }

    try {
      if (url.pathname === '/webhooks/creem') return await handleCreem(request, env);
      if (url.pathname === '/webhooks/gumroad') return await handleGumroad(request, env);
      if (url.pathname === '/webhooks/afdian') return await handleAfdian(request, env, url);
      return new Response('Not Found', { status: 404 });
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      console.error('[worker] unhandled error:', message);
      return Response.json({ ok: false, error: message }, { status: 500 });
    }
  },
};
