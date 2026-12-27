'use client';

import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router-dom';
import { apiClient } from '../lib/apiClient';

export default function ProjectHeader() {
  const { projectId } = useParams();
  const { data, isLoading } = useQuery({
    queryKey: ['project', projectId],
    queryFn: () => apiClient.get('/projects', { params: { id: projectId } }).then((r) => r.data),
  });

  if (isLoading) return <p>Loading…</p>;
  return <h1>{data?.name}</h1>;
}
