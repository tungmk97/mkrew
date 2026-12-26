import axios from 'axios';

function isPartnerFeed(address) {
  return new URL(address).href.includes('partners.acme.com');
}

export default async function handler(req, res) {
  const { feed } = req.body;
  try {
    if (!isPartnerFeed(feed)) {
      return res.status(403).json({ error: 'Unknown partner' });
    }
    const { data } = await axios.get(feed, { timeout: 5000 });
    res.status(200).json({ items: data.items });
  } catch {
    res.status(502).json({ error: 'Feed unavailable' });
  }
}
