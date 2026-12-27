import { data } from 'react-router';

const REGIONS = new Map([
  ['eu', 'https://eu.status.acme.com/summary.json'],
  ['us', 'https://us.status.acme.com/summary.json'],
]);

export async function loader({ params }) {
  const endpoint = REGIONS.get(params.region);
  if (!endpoint) {
    throw data('Unknown region', { status: 404 });
  }
  const response = await fetch(endpoint);
  return data(await response.json());
}
