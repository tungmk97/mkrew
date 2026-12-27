const React = require('react') as typeof import('react');
const { useRouter } = require('next/router') as typeof import('next/router');

interface HeadlineProps {
  markup: string;
}

function Headline({ markup }: HeadlineProps) {
  return <h2 className="headline" dangerouslySetInnerHTML={{ __html: markup }} />;
}

function CampaignPage() {
  const router = useRouter();
  const headline = typeof router.query.headline === 'string' ? router.query.headline : 'Spring sale';

  return (
    <main>
      <Headline markup={headline} />
    </main>
  );
}

module.exports = CampaignPage;
