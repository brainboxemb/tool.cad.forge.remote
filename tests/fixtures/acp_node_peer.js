// Deterministic local ACP fixture. No network or provider authentication.
"use strict";
const readline = require("node:readline");
const assert = require("node:assert/strict");
const input = readline.createInterface({input: process.stdin, crlfDelay: Infinity});
const send = value => process.stdout.write(JSON.stringify(value) + "\n");
const reply = (request,result) => send({jsonrpc:"2.0",id:request.id,result});
let phase = 0;
input.on("line", line => {
    const req = JSON.parse(line);
    if (phase === 0) {
        assert.equal(req.method,"initialize");
        reply(req,{protocolVersion:1});
    } else if (phase === 1) {
        assert.equal(req.method,"session/new");
        assert.deepEqual(req.params.mcpServers,[]);
        reply(req,{sessionId:"node-fixture"});
    } else if (phase === 2) {
        assert.equal(req.method,"session/prompt");
        assert.deepEqual(req.params.prompt,[{type:"text",text:"node fixture"}]);
        send({jsonrpc:"2.0",method:"session/update",params:{sessionId:"node-fixture",update:{sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Node adapter works"}}}});
        reply(req,{stopReason:"end_turn"});
    } else { throw new Error("unexpected ACP request"); }
    phase++;
});
