const express = require('express');
const { execFile } = require('node:child_process');
const { randomUUID } = require('node:crypto');

const router = express.Router();
const PRESETS = { small: '480', medium: '720', large: '1080' };

router.post('/transcode', express.json(), (req, res) => {
  const height = Object.hasOwn(PRESETS, req.body.preset) ? PRESETS[req.body.preset] : PRESETS.medium;
  const output = `/tmp/${randomUUID()}.mp4`;
  const args = ['-i', '/srv/media/intro.mov', '-vf', `scale=-2:${height}`, output];

  execFile('ffmpeg', args, (err) => {
    if (err) return res.status(500).json({ error: 'Transcode failed' });
    res.json({ output });
  });
});

module.exports = router;
