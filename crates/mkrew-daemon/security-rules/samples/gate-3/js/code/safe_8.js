import { sendMail } from '@/lib/mailer';
import { findContact } from '@/lib/contacts';

function fill(text, values) {
  return text.replace(/\{\{(\w+)\}\}/g, (whole, key) =>
    Object.hasOwn(values, key) ? values[key] : whole,
  );
}

export async function POST(request) {
  const { contactId, subject, body } = await request.json();
  const contact = await findContact(contactId);
  if (!contact) {
    return Response.json({ error: 'Unknown contact' }, { status: 404 });
  }
  const text = fill(String(body), { firstName: contact.firstName });
  await sendMail({ to: contact.email, subject: String(subject), text });
  return Response.json({ sent: true });
}
