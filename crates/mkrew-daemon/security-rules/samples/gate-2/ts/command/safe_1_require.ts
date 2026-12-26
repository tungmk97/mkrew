const express = require('express') as typeof import('express');
const { execFileSync } = require('child_process') as typeof import('child_process');

export const network = express.Router();

const INTERFACES = ['eth0', 'eth1', 'wlan0'] as const;

network.get('/interfaces/:name', (req, res) => {
  const name = INTERFACES.find((item) => item === req.params.name);
  if (!name) {
    res.status(404).json({ error: 'no such interface' });
    return;
  }
  const output = execFileSync('ip', ['-j', 'addr', 'show', 'dev', name], {
    encoding: 'utf8',
  });
  res.json(JSON.parse(output));
});
