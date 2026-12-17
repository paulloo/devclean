# DevClean License Auto-Issuer (Cloudflare Worker)

零成本自动签发 **DevClean Pro / Team 离线 Ed25519 授权码**（`DEVCLEAN-<HEX_PAYLOAD>.<HEX_SIG>`），同时兼容 **Creem**、**Gumroad** 和 **爱发电（Afdian）**，与 `crates/core/src/license.rs` 字节级兼容。

## 快速部署（3 分钟）

```bash
cd services/license-worker
npm install

# 1. 写入你的离线 Ed25519 私钥（从 `devclean license keygen` 获取，绝不提交到 Git）
npx wrangler secret put ED25519_SECRET_KEY

# 2. 写入 Resend 发信 API Key（resend.com 免费额度 3,000 封/月）
npx wrangler secret put RESEND_API_KEY

# 3. 按需写入支付平台校验 Secret
npx wrangler secret put CREEM_WEBHOOK_SECRET
npx wrangler secret put GUMROAD_SELLER_ID
npx wrangler secret put AFDIAN_WEBHOOK_TOKEN

# 4. 一键部署到 Cloudflare 全球边缘节点
npm run deploy
```

## Webhook 地址配置

假设部署后的域名为 `https://devclean-license-worker.<your-subdomain>.workers.dev`：
- **Creem**：`POST https://.../webhooks/creem`（监听 `checkout.completed`）
- **Gumroad**：`POST https://.../webhooks/gumroad`（填写在 Settings → Advanced → Ping）
- **爱发电**：`POST https://.../webhooks/afdian?token=<你的AFDIAN_WEBHOOK_TOKEN>`（提示买家在备注填邮箱）
