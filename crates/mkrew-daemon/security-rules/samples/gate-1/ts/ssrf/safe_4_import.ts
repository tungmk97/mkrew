import express, { Request, Response } from 'express';
import axios from 'axios';

const geocoder = axios.create({
  baseURL: process.env.GEOCODER_URL,
  timeout: 3000,
  maxRedirects: 0,
});

const router = express.Router();

router.post('/geocode', express.json(), async (req: Request, res: Response) => {
  const address = String(req.body.address ?? '').trim();
  if (!address) {
    res.status(422).json({ error: 'address required' });
    return;
  }
  const { data } = await geocoder.post('/v2/lookup', { address });
  res.json({ lat: data.lat, lng: data.lng });
});

export default router;
