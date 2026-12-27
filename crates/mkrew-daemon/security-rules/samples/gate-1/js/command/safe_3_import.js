import express from 'express';
import { spawn } from 'node:child_process';

const app = express();
app.use(express.json());

function clamp(value, min, max, fallback) {
  const n = Number.parseInt(value, 10);
  return Number.isNaN(n) ? fallback : Math.min(Math.max(n, min), max);
}

app.post('/thumbnails', (req, res) => {
  const width = clamp(req.body.width, 32, 1024, 256);
  const quality = clamp(req.body.quality, 10, 95, 80);

  const convert = spawn('convert', [
    '/srv/media/cover.png',
    '-resize', `${width}x`,
    '-quality', String(quality),
    '/srv/media/cover-thumb.jpg',
  ]);
  convert.on('close', (code) => res.status(code === 0 ? 201 : 500).json({ width }));
});

export default app;
