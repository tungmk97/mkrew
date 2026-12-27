const express = require('express') as typeof import('express');
const axios = require('axios') as typeof import('axios').default;

export const weather = express.Router();

weather.get('/forecast', async (req, res) => {
  const latitude = Number(req.query.lat);
  const longitude = Number(req.query.lon);
  if (!Number.isFinite(latitude) || !Number.isFinite(longitude)) {
    res.status(400).json({ error: 'coordinates required' });
    return;
  }
  const { data } = await axios.get('https://api.open-meteo.com/v1/forecast', {
    params: { latitude, longitude, current_weather: true },
  });
  res.json(data.current_weather);
});
