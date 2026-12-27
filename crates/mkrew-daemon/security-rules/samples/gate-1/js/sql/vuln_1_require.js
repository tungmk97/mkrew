const express = require('express');
const mysql = require('mysql2/promise');

const router = express.Router();
const pool = mysql.createPool({ uri: process.env.DATABASE_URL });

router.get('/customers', async (req, res, next) => {
  const term = req.query.search || '';
  const sql = "SELECT id, name, email FROM customers WHERE name LIKE '%" + term + "%' LIMIT 50";

  try {
    const [rows] = await pool.query(sql);
    res.json(rows);
  } catch (err) {
    next(err);
  }
});

module.exports = router;
