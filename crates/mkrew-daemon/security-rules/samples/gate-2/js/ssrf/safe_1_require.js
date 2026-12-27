const express = require('express');
const axios = require('axios');

const router = express.Router();
const github = axios.create({ baseURL: 'https://api.github.com', timeout: 5000 });

router.get('/users/:login/repos', async (req, res) => {
  const { login } = req.params;
  if (!/^[a-z\d](?:[a-z\d-]{0,38})$/i.test(login)) {
    return res.status(400).json({ error: 'invalid username' });
  }
  const { data } = await github.get(`/users/${login}/repos`);
  res.json(data.map((repo) => repo.full_name));
});

module.exports = router;
