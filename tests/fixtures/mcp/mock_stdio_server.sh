#!/bin/sh
mode="${MCP_MOCK_MODE:-normal}"

pid_file="${MCP_MOCK_TEST_PID_FILE:-}"
if [ -n "$pid_file" ]; then
  printf '%s\n' "$$" > "$pid_file"
fi

tool_accepted_file="${MCP_MOCK_TOOL_ACCEPTED_FILE:-}"
tool_release_file="${MCP_MOCK_TOOL_RELEASE_FILE:-}"

json_escape() {
  printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g'
}

while IFS= read -r line; do
  request_file="${MCP_MOCK_TEST_REQUEST_FILE:-}"
  if [ -n "$request_file" ]; then
    printf '%s\n' "$$" > "$request_file"
  fi
  method=$(printf '%s' "$line" | sed -n 's/.*"method"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p')
  id=$(printf '%s' "$line" | sed -n 's/.*"id"[[:space:]]*:[[:space:]]*\([^,}]*\).*/\1/p')

  case "$mode" in
    malformed_json)
      printf '{not-json\n'
      exit 0
      ;;
    hang)
      sleep 30
      exit 0
      ;;
  esac

  case "$method" in
    initialize)
      if [ "$mode" = "old_protocol" ]; then
        printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2024-11-05","capabilities":{"tools":{}},"serverInfo":{"name":"mock-mcp","version":"1.0.0"}}}\n' "$id"
      else
        printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-03-26","capabilities":{"tools":{}},"serverInfo":{"name":"mock-mcp","version":"1.0.0"}}}\n' "$id"
      fi
      ;;
    notifications/initialized)
      :
      ;;
    tools/list)
      if [ "$mode" = "protocol_error" ]; then
        printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32603,"message":"mock protocol error"}}\n' "$id"
      elif [ "$mode" = "missing_input_schema" ]; then
        printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"no_schema","description":"No schema"}]}}\n' "$id"
      elif [ "$mode" = "one_valid_one_long" ]; then
        printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"echo","description":"Echo input text","inputSchema":{"type":"object"}},{"name":"this_tool_name_is_far_too_long_for_the_mcp_qualified_name_limit_and_must_fail","description":"Bad","inputSchema":{"type":"object"}}]}}\n' "$id"
      elif [ "$mode" = "list_changed" ]; then
        printf '{"jsonrpc":"2.0","method":"notifications/tools/list_changed","params":{}}\n'
        printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"echo","description":"Echo input text","inputSchema":{"type":"object","properties":{"text":{"type":"string"}}}}]}}\n' "$id"
      elif [ "$mode" = "repeated_cursor" ]; then
        printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"echo","description":"Echo input text","inputSchema":{"type":"object"}}],"nextCursor":"same"}}\n' "$id"
      elif [ "$mode" = "infinite_unique_cursor" ]; then
        printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"echo","description":"Echo input text","inputSchema":{"type":"object"}}],"nextCursor":"cursor-%s"}}\n' "$id" "$id"
      else
        printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"echo","description":"Echo input text","inputSchema":{"type":"object","properties":{"text":{"type":"string"}}}},{"name":"add","description":"Add two integers","inputSchema":{"type":"object","properties":{"a":{"type":"integer"},"b":{"type":"integer"}}}}]}}\n' "$id"
      fi
      ;;
    tools/call)
      if [ "$mode" = "tool_error" ]; then
        printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"mock tool error"}],"isError":true}}\n' "$id"
      else
        if [ "$mode" = "blocked_tool_call" ]; then
          [ -n "$tool_accepted_file" ] && : > "$tool_accepted_file"
          while [ ! -f "$tool_release_file" ]; do
            sleep 0.01
          done
        fi
        text=$(printf '%s' "$line" | sed -n 's/.*"text"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p')
        [ -n "$text" ] || text="ok"
        text=$(json_escape "$text")
        printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"%s"}],"isError":false}}\n' "$id" "$text"
      fi
      ;;
    *)
      if [ -n "$id" ]; then
        printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32601,"message":"method not found"}}\n' "$id"
      fi
      ;;
  esac
done
