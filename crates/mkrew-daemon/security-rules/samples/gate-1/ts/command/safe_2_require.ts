const childProcess = require('child_process');
const util = require('util');

const execFileAsync = util.promisify(childProcess.execFile);

interface Ctx {
  params: { pid: string };
  body?: unknown;
  throw(status: number, message: string): never;
}

async function processInfo(ctx: Ctx): Promise<void> {
  const pid = Number(ctx.params.pid);
  if (!Number.isInteger(pid) || pid <= 0) {
    ctx.throw(400, 'pid must be a positive integer');
  }

  const { stdout } = await execFileAsync('ps', ['-o', 'pid,rss,etime', '-p', String(pid)]);
  ctx.body = { info: stdout.trim() };
}

module.exports = { processInfo };
