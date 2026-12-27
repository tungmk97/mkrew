const express = require('express');
const axios = require('axios');

const router = express.Router();
const weather = axios.create({
  baseURL: 'https://api.open-meteo.com/v1/',
  timeout: 4000,
  maxRedirects: 0,
});

router.get('/weather', async (req, res) => {
  const latitude = Number(req.query.lat);
  const longitude = Number(req.query.lon);
  if (!Number.isFinite(latitude) || !Number.isFinite(longitude)) {
    return res.status(400).json({ error: 'lat and lon are required' });
  }
  const { data } = await weather.get('forecast', {
    params: { latitude, longitude, current_weather: true },
  });
  res.json(data.current_weather);
});

module.exports = router;
