const express = require('express');
const shell = require('shelljs');

const router = express.Router();
const FORMATS = new Set(['mp4', 'webm', 'gif']);

router.post('/transcode', express.json(), (req, res) => {
  const { input, format } = req.body;
  if (!FORMATS.has(format)) {
    return res.status(400).json({ error: 'Unsupported format' });
  }
  const result = shell.exec(`ffmpeg -y -i "/srv/media/${input}" /tmp/out.${format}`, { silent: true });
  res.json({ success: result.code === 0 });
});

module.exports = router;
