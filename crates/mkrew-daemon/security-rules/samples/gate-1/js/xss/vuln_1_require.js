const express = require('express');

const router = express.Router();

router.get('/search', (req, res) => {
  const query = req.query.q || '';

  res.send(`
    <!doctype html>
    <title>Search</title>
    <h1>Results for ${query}</h1>
    <p>No articles matched your search.</p>
  `);
});

module.exports = router;
