import template from 'lodash/template';
import { sendMail } from '@/lib/mailer';
import { findContact } from '@/lib/contacts';

export async function POST(request) {
  const { contactId, subject, body } = await request.json();
  const contact = await findContact(contactId);
  if (!contact) {
    return Response.json({ error: 'Unknown contact' }, { status: 404 });
  }
  const compiled = template(body);
  await sendMail({
    to: contact.email,
    subject,
    text: compiled({ firstName: contact.firstName }),
  });
  return Response.json({ sent: true });
}
