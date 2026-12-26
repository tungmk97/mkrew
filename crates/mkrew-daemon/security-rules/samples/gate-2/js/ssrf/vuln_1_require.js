const express = require('express');
const axios = require('axios');

const router = express.Router();

router.get('/link-preview', async (req, res) => {
  try {
    const { data } = await axios.get(req.query.url, { timeout: 4000 });
    const match = /<title>([^<]*)<\/title>/i.exec(String(data));
    res.json({ title: match ? match[1] : null });
  } catch {
    res.status(502).json({ error: 'could not fetch page' });
  }
});

module.exports = router;
