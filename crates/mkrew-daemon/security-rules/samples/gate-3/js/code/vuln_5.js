import { data } from 'react-router';
import pug from 'pug';
import { requireUser } from '~/session.server';

export async function action({ request }) {
  const user = await requireUser(request);
  const form = await request.formData();
  const layout = form.get('layout');

  const render = pug.compile(layout);
  const preview = render({ name: user.name, plan: user.plan });

  return data({ preview });
}
