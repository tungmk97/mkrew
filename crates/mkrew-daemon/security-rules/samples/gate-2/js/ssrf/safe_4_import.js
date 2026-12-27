import axios from 'axios';

const SERVICES = {
  billing: 'http://billing.internal:8080/health',
  search: 'http://search.internal:9200/_cluster/health',
  mail: 'http://mail.internal:8025/status',
};

export default async function handler(req, res) {
  const name = String(req.query.service);
  if (!Object.hasOwn(SERVICES, name)) {
    return res.status(404).json({ error: 'unknown service' });
  }
  const response = await axios.get(SERVICES[name], { validateStatus: () => true });
  res.status(200).json({ name, up: response.status === 200 });
}
