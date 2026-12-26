export async function getServerSideProps(context) {
  const next = context.query.next;
  return { redirect: { destination: next, permanent: false } };
}
export default function P() { return null; }
