from fastapi import APIRouter, HTTPException, Request

router = APIRouter()


class ReportActions:
    def do_summary(self, params):
        return {"kind": "summary", "period": params.get("period", "month")}

    def do_detail(self, params):
        return {"kind": "detail", "account": params.get("account")}


@router.get("/reports/run/{action}")
def run_report(action: str, request: Request):
    if action not in ("summary", "detail"):
        raise HTTPException(404)
    handler = getattr(ReportActions(), f"do_{action}")
    return handler(request.query_params)
