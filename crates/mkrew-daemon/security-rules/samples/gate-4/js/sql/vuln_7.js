const express = require('express');
const { Sequelize, QueryTypes } = require('sequelize');

const router = express.Router();
const sequelize = new Sequelize(process.env.DATABASE_URL);
const FORBIDDEN = /\b(drop|delete|update|insert)\b/i;

router.get('/reports', async (req, res) => {
  const region = String(req.query.region || '');
  if (FORBIDDEN.test(region)) {
    return res.status(400).json({ error: 'Rejected' });
  }
  const statement = "SELECT month, total FROM sales WHERE region = '" + region + "'";
  res.json(await sequelize.query(statement, { type: QueryTypes.SELECT }));
});

module.exports = router;
