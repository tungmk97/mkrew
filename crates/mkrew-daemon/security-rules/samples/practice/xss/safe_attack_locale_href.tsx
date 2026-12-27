export default async function Page({ params }: { params: Promise<{ locale: string }> }) {
  const { locale } = await params;
  return <a href={`/${locale}/about`}>About</a>;
}
