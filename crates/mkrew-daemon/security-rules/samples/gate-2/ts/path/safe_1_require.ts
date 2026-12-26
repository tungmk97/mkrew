const express = require('express') as typeof import('express');
const fs = require('fs') as typeof import('fs');
const path = require('path') as typeof import('path');

export const reports = express.Router();
const REPORT_DIR = path.resolve('reports');

reports.get('/', (req, res) => {
  const name = path.basename(String(req.query.name ?? ''));
  if (!name.endsWith('.csv')) {
    res.status(400).json({ error: 'csv files only' });
    return;
  }
  const stream = fs.createReadStream(path.join(REPORT_DIR, name));
  stream.on('error', () => res.sendStatus(404));
  res.type('text/csv');
  stream.pipe(res);
});
