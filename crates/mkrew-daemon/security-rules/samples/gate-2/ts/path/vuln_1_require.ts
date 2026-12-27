const express = require('express') as typeof import('express');
const fs = require('fs') as typeof import('fs');
const path = require('path') as typeof import('path');

export const logs = express.Router();
const LOG_DIR = '/var/log/myapp';

logs.get('/:service', (req, res) => {
  const day = typeof req.query.day === 'string' ? req.query.day : 'today';
  const file = path.join(LOG_DIR, req.params.service, `${day}.log`);
  fs.readFile(file, 'utf8', (err, text) => {
    if (err) {
      res.status(404).json({ error: 'log not found' });
      return;
    }
    res.type('text/plain').send(text);
  });
});
