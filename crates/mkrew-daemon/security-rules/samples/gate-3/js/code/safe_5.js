import { data } from 'react-router';
import template from 'lodash/template';

const invoiceLine = template('${ quantity } x ${ item }');

export async function action({ request }) {
  const form = await request.formData();
  const line = invoiceLine({
    quantity: Number(form.get('quantity')) || 1,
    item: String(form.get('item') ?? ''),
  });
  return data({ line });
}
