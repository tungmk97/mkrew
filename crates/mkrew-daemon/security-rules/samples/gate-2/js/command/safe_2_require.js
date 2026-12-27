const express = require('express');
const { spawn } = require('child_process');

const app = express();
app.use(express.json());

const REPORTS = new Map([
  ['disk', ['df', ['-h']]],
  ['memory', ['free', ['-m']]],
  ['uptime', ['uptime', []]],
]);

app.post('/system/report', (req, res) => {
  const entry = REPORTS.get(req.body.kind);
  if (!entry) return res.sendStatus(404);
  const [bin, args] = entry;
  const child = spawn(bin, args);
  const chunks = [];
  child.stdout.on('data', (chunk) => chunks.push(chunk));
  child.on('close', () => res.json({ report: Buffer.concat(chunks).toString() }));
});

module.exports = app;
