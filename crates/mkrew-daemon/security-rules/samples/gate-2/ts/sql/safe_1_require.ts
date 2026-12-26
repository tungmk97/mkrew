const express = require('express') as typeof import('express');
const mysql = require('mysql2') as typeof import('mysql2');

const connection = mysql.createConnection(process.env.DATABASE_URL!);
export const profile = express.Router();

profile.put('/profile/:userId', express.json(), (req, res) => {
  const changes = {
    nickname: String(req.body.nickname ?? ''),
    bio: String(req.body.bio ?? ''),
  };
  connection.query(
    'UPDATE profiles SET ? WHERE user_id = ?',
    [changes, req.params.userId],
    (error) => {
      if (error) return res.sendStatus(500);
      res.sendStatus(204);
    },
  );
});
