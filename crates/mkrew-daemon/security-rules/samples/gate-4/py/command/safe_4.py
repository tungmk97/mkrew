import shlex
import subprocess

from fastapi import APIRouter, Form

router = APIRouter()


def count_matches(term: str) -> int:
    pipeline = f"grep -F -e {shlex.quote(term)} /var/log/shop/access.log | wc -l"
    output = subprocess.check_output(pipeline, shell=True, text=True, timeout=20)
    return int(output.strip() or 0)


@router.post("/reports/hits")
def hits(term: str = Form(..., min_length=2)):
    return {"term": term, "count": count_matches(term)}
