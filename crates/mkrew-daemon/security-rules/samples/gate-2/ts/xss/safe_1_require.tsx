const React = require('react') as typeof import('react');
const { useSearchParams } = require('next/navigation') as typeof import('next/navigation');

function SearchSummary({ total }: { total: number }) {
  const params = useSearchParams();
  const query = params.get('q') ?? '';

  return (
    <header>
      <h1>Results for “{query}”</h1>
      <p>
        {total} matches for <mark>{query}</mark>
      </p>
    </header>
  );
}

module.exports = SearchSummary;
