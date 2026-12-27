const express = require('express');
const Database = require('better-sqlite3');

const db = new Database('inventory.db');
const app = express();

const SORT_COLUMNS = ['name', 'quantity', 'updated_at'];

app.get('/items', (req, res) => {
  const column = SORT_COLUMNS.includes(req.query.sort) ? req.query.sort : 'name';
  const direction = req.query.dir === 'desc' ? 'DESC' : 'ASC';
  const statement = db.prepare(
    `SELECT * FROM items WHERE warehouse = ? ORDER BY ${column} ${direction}`
  );
  res.json(statement.all(req.query.warehouse ?? 'main'));
});

module.exports = app;
