const express = require('express');
const { QueryTypes } = require('sequelize');
const { sequelize } = require('../models');

const router = express.Router();
const BANNED = /\b(drop|delete|insert|update)\b/i;

router.get('/employees', async (req, res) => {
  const department = String(req.query.department || '');
  if (BANNED.test(department)) {
    return res.status(400).json({ error: 'Invalid department' });
  }
  const rows = await sequelize.query(
    `SELECT id, full_name FROM employees WHERE department = '${department}'`,
    { type: QueryTypes.SELECT },
  );
  res.json(rows);
});

module.exports = router;
