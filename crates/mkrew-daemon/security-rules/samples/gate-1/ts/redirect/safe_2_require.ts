const { URL } = require('url');

interface Ctx {
  query: { url?: string };
  redirect(url: string): void;
  throw(status: number, message: string): never;
}

const PARTNERS = new Set(['docs.example.com', 'status.example.com']);

function outbound(ctx: Ctx): void {
  let destination;
  try {
    destination = new URL(ctx.query.url ?? '');
  } catch {
    ctx.throw(400, 'invalid link');
  }
  if (destination.protocol !== 'https:' || !PARTNERS.has(destination.hostname)) {
    ctx.throw(403, 'destination not permitted');
  }
  ctx.redirect(destination.href);
}

module.exports = { outbound };
