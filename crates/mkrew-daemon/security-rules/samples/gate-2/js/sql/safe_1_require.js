const express = require('express');
const { Pool } = require('pg');

const router = express.Router();
const pool = new Pool();

router.post('/sessions/lookup', express.json(), async (req, res) => {
  const { email } = req.body;
  const result = await pool.query({
    text: 'SELECT id, display_name FROM users WHERE lower(email) = lower($1)',
    values: [email],
  });
  if (result.rowCount === 0) {
    return res.sendStatus(404);
  }
  res.json(result.rows[0]);
});

module.exports = router;
