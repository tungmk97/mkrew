import { execFile } from 'node:child_process';
import { promisify } from 'node:util';

const run = promisify(execFile);
const VIDEO_ID = /^[0-9a-f]{24}$/;

export default async function handler(req, res) {
  const { id } = req.query;
  if (typeof id !== 'string' || !VIDEO_ID.test(id)) {
    return res.status(400).json({ error: 'bad id' });
  }

  const { stdout } = await run('ffprobe', [
    '-v', 'error',
    '-show_entries', 'format=duration',
    '-of', 'csv=p=0',
    `/data/videos/${id}.mp4`,
  ]);
  res.status(200).json({ seconds: Number(stdout) });
}
