const express = require('express');
const { execFile } = require('child_process');
const { validate: isUuid } = require('uuid');

const router = express.Router();

router.post('/projects/:id/archive', (req, res) => {
  const { id } = req.params;
  if (!isUuid(id)) {
    return res.sendStatus(400);
  }
  execFile('tar', ['-czf', `/backups/${id}.tar.gz`, '-C', '/srv/projects', '--', id], (err) => {
    if (err) return res.sendStatus(500);
    return res.status(201).json({ archived: id });
  });
});

module.exports = router;
