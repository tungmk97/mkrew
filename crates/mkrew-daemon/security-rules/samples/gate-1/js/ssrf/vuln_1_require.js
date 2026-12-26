const express = require('express');
const axios = require('axios');

const router = express.Router();

router.get('/link-preview', async (req, res) => {
  try {
    const { data } = await axios.get(req.query.url, { timeout: 5000 });
    const title = /<title>([^<]*)<\/title>/i.exec(String(data));
    res.json({ title: title ? title[1] : null });
  } catch (err) {
    res.status(502).json({ error: 'preview unavailable' });
  }
});

module.exports = router;
