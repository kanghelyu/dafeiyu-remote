
import json, subprocess, queue, threading, sys
v={"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientInfo":{"name":"qa-smoke","version":"1"},"io.modelcontextprotocol/clientCapabilities":{}}
if len(sys.argv)<2: raise SystemExit("usage: smoke.py COMMAND...")
p=subprocess.Popen(sys.argv[1:],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
q=queue.Queue()
def pump():
    for line in p.stdout: q.put(line)
    q.put(None)
threading.Thread(target=pump,daemon=True).start()
def write(x):
    p.stdin.write(x+b"\n")
    p.stdin.flush()
def recv():
    line=q.get(timeout=10)
    assert line is not None, "unexpected EOF"
    return json.loads(line)
def rpc(method, params, id=None, notification=False):
    o={"jsonrpc":"2.0","method":method,"params":params}
    if not notification:o["id"]=id
    write(json.dumps(o).encode("ascii"))
    if not notification:
        r=recv()
        assert r["id"]==id,(r,id)
        return r
try:
    assert rpc("tools/list",{},0)["error"]["code"]==-32000
    d=rpc("server/discover",{"_meta":v},1)["result"]
    assert d["resultType"]=="complete"
    assert d["supportedVersions"]==["2026-07-28"]
    assert d["_meta"]["io.modelcontextprotocol/serverInfo"]["name"]=="dfy-mcp-qa"
    assert rpc("server/discover",{"_meta":{**v,"io.modelcontextprotocol/protocolVersion":"1999-01-01"}},2)["error"]["code"]==-32022
    assert rpc("initialize",{"protocolVersion":"2025-11-25","clientInfo":{"name":"smoke","version":"1"},"capabilities":{}},3)["result"]["protocolVersion"]=="2025-11-25"
    rpc("notifications/initialized",{},notification=True)
    for n,m in enumerate(({},{"_meta":v}),4):
        res=rpc("tools/list",m,n)["result"]
        assert set(x["name"] for x in res["tools"])=={"qa_service_status","qa_platform_contract","qa_validate_revocation"}
        assert (res.get("resultType")=="complete")==bool(m)
    def call(name,args,i):
        return rpc("tools/call",{"_meta":v,"name":name,"arguments":args},i)
    for n,platform in enumerate(("Windows","macOS","Linux","Android"),6):
        res=call("qa_platform_contract",{"platform":platform},n)["result"]["structuredContent"]
        assert res["selected_platforms"]==[platform]
        assert res["capability_summary"]["synthetic_only"] is True
        assert res["assertions"]["actual_device_status_asserted"] is False
    for n,k in enumerate((111,112),11):
        result=call("qa_validate_revocation",{"stopped_epoch":901,"stop_seq":111,"frames":[{"epoch":901,"seq":k},{"epoch":902,"seq":113}]},n)["result"]
        data=result["structuredContent"]
        assert result["resultType"]=="complete"
        assert json.loads(result["content"][0]["text"])==data
        assert data["matching_epoch_later_count"]==int(k>111)
        assert data["other_epoch_count"]==1
        assert not any(key in data for key in ("stopped_epoch","stop_seq","frames","matching_epoch_later_frames"))
    assert call("qa_validate_revocation",{"stopped_epoch":901,"stop_seq":-1,"frames":[]},13)["error"]["code"]==-32602
    assert call("qa_platform_contract",{"platform":"Windows","path":"SYNTHETIC_DENY_MARKER"},14)["error"]["code"]==-32602
    assert "SYNTHETIC_DENY_MARKER" not in json.dumps(call("not_a_tool",{"path":"SYNTHETIC_DENY_MARKER"},15))
    assert d["capabilities"] == {"tools": {}, "resources": {}}
    platforms_uri = "dafeiyu://qa/platforms"
    service_uri = "dafeiyu://qa/service"
    for index, meta in enumerate(({}, {"_meta": v})):
        rid = 20 + index * 10
        found = rpc("resources/list", meta, rid)["result"]
        assert {entry["uri"] for entry in found["resources"]} == {platforms_uri, service_uri}
        assert (found.get("resultType") == "complete") == bool(meta)
        assert rpc("resources/templates/list", meta, rid+1)["result"]["resourceTemplates"] == []
        status = rpc("resources/read", {**meta, "uri": service_uri}, rid+2)["result"]["contents"]
        assert len(status) == 1 and status[0]["uri"] == service_uri
        info = json.loads(status[0]["text"])
        assert info["scope"] == "synthetic_qa_only" and not info["device_or_session_access"]
        assert info["target_os"] and info["target_arch"]
        contract = rpc("resources/read", {**meta, "uri": platforms_uri}, rid+3)["result"]["contents"]
        assert len(contract) == 1
        assert not json.loads(contract[0]["text"])["assertions"]["actual_device_status_asserted"]
        denied = rpc("resources/read", {**meta, "uri": "file:///SYNTHETIC_DENY_MARKER"}, rid+4)
        assert denied["error"]["code"] == (-32602 if meta else -32002)
        assert "SYNTHETIC_DENY_MARKER" not in json.dumps(denied)
        assert rpc("resources/subscribe", {**meta, "uri": service_uri}, rid+5)["error"]["code"] == -32601
    info_tool = call("qa_service_status", {}, 50)["result"]["structuredContent"]
    assert info_tool == info
    assert call("qa_service_status", {"path": "SYNTHETIC_DENY_MARKER"}, 51)["error"]["code"] == -32602
    write(b'{broken')
    assert recv()["error"]["code"]==-32700
    write(b' '+b'0'*16384)
    assert recv()["error"]["code"]==-32600
    assert q.get(timeout=10) is None
    assert p.wait(timeout=10)==0
    assert not p.stderr.read()
    print("PASS: live stdio, both eras, four labels, build information, static resources, revocation boundary, denial and bounded framing")
finally:
    if p.poll() is None:
        p.kill()
        p.wait()

