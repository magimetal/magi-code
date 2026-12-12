(readBatchSize, maxBatchCalls) => {
    const nativeBridge = globalThis.__bridge;
    const stringify = JSON.stringify, parse = JSON.parse;
    const isArray = Array.isArray, toString = String;
    const trim = Function.prototype.call.bind(String.prototype.trim);
    const ArgumentError = TypeError, floor = Math.floor;
    const fail = message => { throw new ArgumentError(message); };
    const bridge = (...args) => parse(nativeBridge(...args));
    const defineProperty = Object.defineProperty;
    const hasOwn = Function.prototype.call.bind(Object.prototype.hasOwnProperty);
    const throwToolError = message => { throw new Error(message); };
    const errorText = error => typeof error === 'string' ? error
        : typeof error?.message === 'string' ? error.message : stringify(error) ?? 'unknown error';
    // Keep convenience accessors out of JSON. Assignment replaces them with plain data.
    const accessor = (object, key, get) => defineProperty(object, key, {
        configurable: true,
        get,
        set: value => defineProperty(object, key, {value, writable: true, enumerable: true, configurable: true})
    });
    const guardProperty = (object, key, message) => accessor(object, key, () => throwToolError(message));
    const guardResult = (name, result) => {
        if (result === null || typeof result !== 'object') return result;
        if (result.success === false && !hasOwn(result, 'content')) {
            guardProperty(result, 'content',
                `tool '${name}' failed: ${errorText(result.error)}; check result.success before reading content`);
            return result;
        }
        const content = result.content;
        if (content === null || typeof content !== 'object' || !isArray(content.files) || hasOwn(content, 'text'))
            return result;
        const file = content.files[0];
        if (name === 'read' && result.success === true && content.files.length === 1 && file?.success === true)
            accessor(content, 'text', () => file.text);
        else
            guardProperty(content, 'text', "tool '" + name + "' returns content.files, not content.text");
        return result;
    };
    delete globalThis.__bridge;
    const readMany = ({paths, intent}) => {
        if (!isArray(paths) || paths.length > readBatchSize * maxBatchCalls)
            fail(`readMany requires at most ${readBatchSize * maxBatchCalls} paths`);
        if (typeof intent !== 'string' || !trim(intent))
            fail('readMany requires a nonblank intent');
        const calls = [];
        for (let i = 0; i < paths.length; i++) {
            const path = paths[i];
            if (typeof path !== 'string' || !trim(path))
                fail('readMany paths must be nonblank strings');
            const group = floor(i / readBatchSize);
            if (i % readBatchSize === 0) calls[group] = {name: 'read', args: {paths: [], intent}};
            calls[group].args.paths[i % readBatchSize] = path;
        }
        const results = bridge('call_all', '', stringify(calls));
        const files = [];
        let success = true, complete = true, requestComplete = true, anySuccess = false;
        for (let group = 0; group < calls.length; group++) {
            const result = results[group];
            const entries = result?.content?.files;
            success = success && result?.success === true;
            for (let index = 0; index < calls[group].args.paths.length; index++) {
                const path = calls[group].args.paths[index];
                const entry = isArray(entries) ? entries[index] : undefined;
                const file = entry?.path === path ? entry : {
                    path, text: '', success: false, complete: false, request_complete: false,
                    omitted: true, error: result?.error ?? 'Read result omitted requested path'
                };
                files[files.length] = file;
                success = success && file.success === true;
                complete = complete && file.success === true && file.complete === true;
                requestComplete = requestComplete && result?.success === true &&
                    file.success === true && file.request_complete === true;
                anySuccess = anySuccess || file.success === true;
            }
        }
        return guardResult('read', {success, content: {files, complete, request_complete: requestComplete,
            outcome: requestComplete ? 'complete' : anySuccess ? 'partial' : 'failed'}});
    };
    Object.defineProperty(globalThis, 'tools', {value: Object.freeze({
        list: () => bridge('list', '', '{}'),
        search: query => bridge('search', toString(query), '{}'),
        describe: name => bridge('describe', toString(name), '{}'),
        budget: () => bridge('budget', '', '{}'),
        call: (name, args) => guardResult(toString(name), bridge('call', toString(name), stringify(args))),
        callAll: calls => {
            const results = bridge('call_all', '', stringify(calls));
            for (let i = 0; i < results.length; i++) guardResult(toString(calls[i]?.name), results[i]);
            return results;
        },
        readMany
    }), writable: false, configurable: false});
}
