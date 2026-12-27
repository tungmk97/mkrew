import os

from fastapi import APIRouter, Header

router = APIRouter(prefix="/system")


class LogSearch:
    def __init__(self, log_file: str):
        self.log_file = log_file

    def matching(self, needle: str) -> list[str]:
        with os.popen(f'grep -F "{needle}" {self.log_file} | tail -n 50') as stream:
            return stream.read().splitlines()


search = LogSearch("/var/log/app/access.log")


@router.get("/traces")
def traces(x_request_id: str = Header(...)):
    return {"lines": search.matching(x_request_id)}
