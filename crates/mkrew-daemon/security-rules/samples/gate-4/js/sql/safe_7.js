const express = require('express');
const { Sequelize, QueryTypes } = require('sequelize');

const router = express.Router();
const sequelize = new Sequelize(process.env.DATABASE_URL);

router.get('/reports', async (req, res) => {
  const rows = await sequelize.query('SELECT month, total FROM sales WHERE region = :region', {
    replacements: { region: String(req.query.region || '') },
    type: QueryTypes.SELECT,
  });
  res.json(rows);
});

module.exports = router;
