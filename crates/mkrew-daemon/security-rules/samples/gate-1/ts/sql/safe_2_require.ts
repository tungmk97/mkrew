const express = require('express');
const { Sequelize, QueryTypes } = require('sequelize');

type Req = { body: { playerId: unknown; score: unknown } };
type Res = { status(code: number): Res; end(): void };

const sequelize = new Sequelize(process.env.DATABASE_URL);
const router = express.Router();

router.post('/scores', express.json(), async (req: Req, res: Res) => {
  const playerId = Number(req.body.playerId);
  const score = Number(req.body.score);
  if (!Number.isInteger(playerId) || !Number.isFinite(score)) {
    return res.status(400).end();
  }
  await sequelize.query('INSERT INTO scores (player_id, value) VALUES (?, ?)', {
    replacements: [playerId, score],
    type: QueryTypes.INSERT,
  });
  res.status(201).end();
});

module.exports = router;
