const express = require('express');
const axios = require('axios');

const router = express.Router();
const github = axios.create({ baseURL: 'https://api.github.com' });

router.get('/search/repos', async (req, res, next) => {
  try {
    const { data } = await github.get('/search/repositories', {
      params: { q: req.query.q, per_page: 10 },
    });
    res.json(data.items);
  } catch (err) {
    next(err);
  }
});

module.exports = router;
