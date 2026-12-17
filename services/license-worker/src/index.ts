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

async function sendLicenseEmail(
  env: Env,
  toEmail: string,
  licenseKey: string,
  orderId: string,
  tier: 'pro' | 'team',
): Promise<void> {
  const tierLabel = tier === 'team' ? 'Team' : 'Pro';
  const text = [
    `Thank you for supporting DevClean (${tierLabel})!`,
    '',
    `Order ID: ${orderId}`,
    '',
    'Your 100% Offline Ed25519 License Key:',
    licenseKey,
    '',
    'How to activate (zero login, zero internet required):',
    '1. Download DevClean: https://github.com/paulloo/devclean/releases',
    '2. Open DevClean -> Click "规则库 / 设置" (bottom-left) -> Paste key under "Pro / Team 离线授权" -> Click "激活".',
    `   Or via CLI: devclean license activate "${licenseKey}"`,
    '',
    '14-day no-questions-asked refund: reply to this email with your Order ID.',
  ].join('\n');

  const res = await fetch('https://api.resend.com/emails', {
    method: 'POST',
    headers: {
      Authorization: `Bearer ${env.RESEND_API_KEY}`,
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({
      from: env.FROM_EMAIL,
      to: [toEmail],
      subject: `Your DevClean ${tierLabel} Offline License Key`,
      text,
    }),
  });

  if (!res.ok) {
    const detail = await res.text();
    throw new Error(`Resend email failed (${res.status}): ${detail}`);
  }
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
      customer?: { email?: string };
      product?: { name?: string };
    };
  };

  if (evt.eventType !== 'checkout.completed') {
    return Response.json({ ignored: true, eventType: evt.eventType });
  }

  const email = evt.object?.customer?.email?.trim();
  if (!email) return new Response('Missing customer email', { status: 400 });

  const productName = (evt.object?.product?.name ?? '').toLowerCase();
  const tier: 'pro' | 'team' = productName.includes('team') ? 'team' : 'pro';
  const orderId = evt.object?.id ?? 'creem-order';

  const key = await signDevCleanLicense(buildPayload(env, email, tier), env.ED25519_SECRET_KEY);
  await sendLicenseEmail(env, email, key, orderId, tier);

  return Response.json({ ok: true, provider: 'creem', tier });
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
  const key = await signDevCleanLicense(buildPayload(env, email, tier), env.ED25519_SECRET_KEY);

  try {
    await sendLicenseEmail(env, email, key, orderId, tier);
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
    const key = await signDevCleanLicense(buildPayload(env, email, tier), env.ED25519_SECRET_KEY);
    await sendLicenseEmail(env, email, key, orderId, tier);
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
