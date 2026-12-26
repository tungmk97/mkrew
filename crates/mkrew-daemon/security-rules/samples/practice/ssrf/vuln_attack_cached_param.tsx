export default async function Page(props: { searchParams: Promise<{ feed: string }> }) {
  const sp = await props.searchParams;
  const res = await fetch(sp.feed);
  return <pre>{await res.text()}</pre>;
}
