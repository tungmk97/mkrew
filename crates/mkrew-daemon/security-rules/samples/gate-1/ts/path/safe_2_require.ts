const fs = require('fs');
const path = require('path');

interface Ctx {
  query: { entry?: string };
  body?: unknown;
  type: string;
  throw(status: number): never;
}

const LOG_DIR = path.resolve('/var/log/service');

function tailLog(ctx: Ctx): void {
  const fileName: string = path.basename(String(ctx.query.entry ?? 'app'));
  const target: string = path.join(LOG_DIR, `${fileName}.log`);
  if (!fs.existsSync(target)) {
    ctx.throw(404);
  }
  ctx.type = 'text/plain';
  ctx.body = fs.createReadStream(target);
}

module.exports = { tailLog };
