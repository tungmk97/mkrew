export default function Page({
  searchParams,
}: {
  searchParams: { m: string };
}) {
  return <div dangerouslySetInnerHTML={{ __html: searchParams.m }} />;
}
