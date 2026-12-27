const express = require('express');
const mysql = require('mysql2/promise');

const router = express.Router();
const pool = mysql.createPool({ uri: process.env.DATABASE_URL });

router.post('/tickets', express.json(), async (req, res, next) => {
  const subject = String(req.body.subject || '').slice(0, 200);
  const body = String(req.body.body || '');

  try {
    const [result] = await pool.execute(
      'INSERT INTO tickets (subject, body, opened_at) VALUES (?, ?, NOW())',
      [subject, body],
    );
    res.status(201).json({ id: result.insertId });
  } catch (err) {
    next(err);
  }
});

module.exports = router;
