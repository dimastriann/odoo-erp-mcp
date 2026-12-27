const { createApp, ref, computed, onMounted, watch } = Vue;

createApp({
    setup() {
        const isDark = ref(localStorage.getItem('theme') !== 'light');
        const authenticated = ref(false);
        const loginForm = ref({ username: '', password: '' });
        const loginError = ref('');
        const formError = ref('');
        const config = ref({ global_settings: { default_mode: 'crud' }, instances: [], prompts: [] });
        const approvals = ref([]);
        const tools = ref([]);
        const serverVersion = ref('—');
        const instanceSearch = ref('');
        const toolSearch = ref('');
        const toolCapability = ref('all');
        const showInstanceModal = ref(false);
        const showPromptModal = ref(false);
        const showFolderModal = ref(false);
        const testingConnection = ref(false);
        const connectionTest = ref(null);
        const testingInstances = ref({});
        const instanceTestResults = ref({});
        const newInstance = ref({});
        const newPrompt = ref({});
        const newFolder = ref({});
        const folderFilter = ref('');
        const storedPageSize = Number(localStorage.getItem('odooPageSize'));
        const pageSize = ref([20, 50, 100, 1000].includes(storedPageSize) ? storedPageSize : 20);
        const instancePage = ref(1);
        const toolPage = ref(1);
        const promptPage = ref(1);
        const approvalPage = ref(1);
        const capabilities = ['read', 'create', 'update', 'delete', 'workflow', 'financial', 'admin', 'approve'];

        const activeCount = computed(() => config.value.instances.filter(item => item.active).length);
        const filteredInstances = computed(() => {
            const query = instanceSearch.value.trim().toLowerCase();
            return config.value.instances.filter(item => {
                const matchesFolder = !folderFilter.value
                    || (folderFilter.value === '__none__' ? !item.folder_id : item.folder_id === folderFilter.value);
                const matchesQuery = !query || [item.name, item.url, item.db, item.username]
                    .some(value => String(value || '').toLowerCase().includes(query));
                return matchesFolder && matchesQuery;
            });
        });
        const foldersById = computed(() => Object.fromEntries((config.value.folders || []).map(folder => [folder.id, folder.name])));
        const getFolderName = instance => foldersById.value[instance.folder_id] || 'Ungrouped';
        const toolCapabilities = computed(() => [...new Set(tools.value.map(tool => tool.capability))].sort());
        const filteredTools = computed(() => {
            const query = toolSearch.value.trim().toLowerCase();
            return tools.value.filter(tool => {
                const matchesCapability = toolCapability.value === 'all' || tool.capability === toolCapability.value;
                const matchesQuery = !query || [tool.name, tool.description, tool.capability]
                    .some(value => String(value || '').toLowerCase().includes(query));
                return matchesCapability && matchesQuery;
            });
        });
        const instancePaged = computed(() => OdooAdminPagination.paginate(filteredInstances.value, instancePage.value, pageSize.value));
        const toolPaged = computed(() => OdooAdminPagination.paginate(filteredTools.value, toolPage.value, pageSize.value));
        const promptPaged = computed(() => OdooAdminPagination.paginate(config.value.prompts || [], promptPage.value, pageSize.value));
        const approvalPaged = computed(() => OdooAdminPagination.paginate(approvals.value, approvalPage.value, pageSize.value));
        const toolsTotal = computed(() => tools.value.length);
        const toolsEnabled = computed(() => tools.value.filter(tool => tool.enabled).length);
        const toolsDisabled = computed(() => toolsTotal.value - toolsEnabled.value);
        const folderCounts = computed(() => {
            const counts = {};
            for (const instance of config.value.instances) {
                const key = instance.folder_id && foldersById.value[instance.folder_id] ? instance.folder_id : '__none__';
                counts[key] = (counts[key] || 0) + 1;
            }
            return counts;
        });
        const folderCount = id => folderCounts.value[id] || 0;
        const ungroupedCount = computed(() => folderCounts.value.__none__ || 0);
        const toolStatsFor = instance => {
            const disabled = new Set(instance.disabled_tools || []);
            const active = tools.value.filter(tool => tool.enabled && !disabled.has(tool.name)).length;
            return { total: tools.value.length, active, disabled: tools.value.length - active };
        };

        function setPage(target, value) {
            const pages = {
                instance: instancePage,
                tool: toolPage,
                prompt: promptPage,
                approval: approvalPage
            };
            const page = pages[target];
            if (page) page.value = Math.max(1, Number(value) || 1);
        }
        function setPageSize(value) {
            pageSize.value = Number(value);
            localStorage.setItem('odooPageSize', String(pageSize.value));
            instancePage.value = 1;
            toolPage.value = 1;
            promptPage.value = 1;
            approvalPage.value = 1;
        }
        watch([instanceSearch, folderFilter], () => { instancePage.value = 1; });
        watch([toolSearch, toolCapability], () => { toolPage.value = 1; });
        watch(() => config.value.prompts.length, () => { promptPage.value = 1; });
        watch(() => approvals.value.length, () => { approvalPage.value = 1; });
        watch(newInstance, () => { if (!testingConnection.value) connectionTest.value = null; }, { deep: true });

        async function api(url, options = {}) {
            const response = await fetch(url, options);
            if (response.status === 401) authenticated.value = false;
            return response;
        }

        async function fetchConfig() {
            const response = await api('/api/config');
            if (!response.ok) return;
            config.value = await response.json();
            instanceTestResults.value = {};
            await fetchApprovals();
            await fetchTools();
            authenticated.value = true;
        }

        async function fetchTools() {
            const response = await api('/api/tools');
            if (response.ok) tools.value = (await response.json()).tools || [];
        }

        async function setToolEnabled(name, enabled) {
            const disabled = new Set(tools.value.filter(tool => !tool.enabled).map(tool => tool.name));
            if (enabled) disabled.delete(name);
            else disabled.add(name);
            const response = await api('/api/tools', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ disabled: [...disabled] }) });
            if (response.ok) await fetchTools();
        }

        async function fetchApprovals() {
            const response = await api('/api/approvals');
            if (response.ok) approvals.value = (await response.json()).approvals || [];
        }

        async function decideApproval(id, decision) {
            const response = await api(`/api/approvals/${id}/${decision}`, { method: 'POST' });
            if (response.ok) await fetchApprovals();
        }

        const approveApproval = id => decideApproval(id, 'approve');
        const rejectApproval = id => decideApproval(id, 'reject');

        function approvalSummaryLines(approval) {
            const summary = approval?.summary || {};
            const lines = [];
            if (summary.workflow) lines.push(`Workflow: ${summary.workflow}${summary.method ? ` (${summary.method})` : ''}`);
            const count = Number(summary.record_count || 0);
            if (count) {
                const ids = Array.isArray(summary.record_ids) ? summary.record_ids : [];
                const shown = ids.length ? ` [${ids.join(', ')}${count > ids.length ? ', …' : ''}]` : '';
                lines.push(`Records: ${count}${shown}`);
            }
            if (summary.values && Object.keys(summary.values).length) lines.push(`Values: ${JSON.stringify(summary.values)}`);
            if (summary.kwargs && Object.keys(summary.kwargs).length) lines.push(`Arguments: ${JSON.stringify(summary.kwargs)}`);
            return lines;
        }

        async function fetchVersion() {
            const response = await fetch('/api/version');
            if (response.ok) serverVersion.value = (await response.json()).version;
        }

        async function login() {
            loginError.value = '';
            const response = await api('/api/login', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(loginForm.value) });
            if (!response.ok) return void (loginError.value = 'Invalid username or password.');
            loginForm.value.password = '';
            await fetchConfig();
        }

        async function logout() {
            await api('/api/logout', { method: 'POST' });
            authenticated.value = false;
        }

        function openInstanceModal(item = null) {
            formError.value = '';
            connectionTest.value = null;
            testingConnection.value = false;
            const scopedPolicy = item?.permissions ? { models: item.permissions.models || {}, operations: item.permissions.operations || {} } : { models: {}, operations: {} };
            newInstance.value = item
                ? { ...item, folder_id: item.folder_id || '', disabled_tools: [...(item.disabled_tools || [])], mode: item.mode || 'inherit', credential_source: item.password_env ? 'environment' : 'inline', policy_enabled: !!item.permissions, capability_allow: [...(item.permissions?.allow || [])], capability_deny: [...(item.permissions?.deny || [])], scoped_policy_json: JSON.stringify(scopedPolicy, null, 2), confirm_empty_policy: false }
                : { id: '', name: '', url: '', db: '', username: '', password: '', password_env: '', active: false, rpc_transport: 'auto', folder_id: '', disabled_tools: [], mode: 'inherit', credential_source: 'environment', policy_enabled: false, capability_allow: [], capability_deny: [], scoped_policy_json: JSON.stringify(scopedPolicy, null, 2), confirm_empty_policy: false };
            showInstanceModal.value = true;
        }

        function toggleInstanceTool(name) {
            const values = newInstance.value.disabled_tools;
            const index = values.indexOf(name);
            if (index >= 0) values.splice(index, 1);
            else values.push(name);
        }

        function openPromptModal(item = null) {
            formError.value = '';
            newPrompt.value = item ? { ...item } : { id: '', name: '', content: '' };
            showPromptModal.value = true;
        }

        function instanceTestPayload() {
            const instance = newInstance.value;
            const payload = {
                id: instance.id || null,
                url: String(instance.url || '').trim(),
                db: String(instance.db || '').trim(),
                username: String(instance.username || '').trim(),
                rpc_transport: instance.rpc_transport || 'auto',
                password: '',
                password_env: null
            };
            if (instance.credential_source === 'environment') {
                payload.password_env = String(instance.password_env || '').trim();
            } else {
                payload.password = instance.password || '';
            }
            return payload;
        }

        async function testInstanceConnection() {
            formError.value = '';
            connectionTest.value = null;
            const payload = instanceTestPayload();
            if (!payload.url || !payload.db || !payload.username) {
                return void (formError.value = 'URL, database, and username are required to test the connection.');
            }
            if (newInstance.value.credential_source === 'environment' && !payload.password_env) {
                return void (formError.value = 'Environment variable name is required.');
            }
            if (newInstance.value.credential_source === 'inline' && !payload.password && (!newInstance.value.id || newInstance.value.password_env)) {
                return void (formError.value = 'Enter a password or API key to test this connection.');
            }
            testingConnection.value = true;
            try {
                const response = await api('/api/instances/test', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify(payload)
                });
                const data = await response.json().catch(() => ({}));
                if (data.ok) {
                    connectionTest.value = { ok: true, message: `${data.message} (${data.latency_ms} ms)` };
                } else {
                    connectionTest.value = { ok: false, message: data.error?.message || 'Connection test failed.' };
                }
            } catch (_) {
                connectionTest.value = { ok: false, message: 'Connection test failed.' };
            } finally {
                testingConnection.value = false;
            }
        }

        function instanceTestPayload(instance) {
            return {
                id: instance.id || null,
                url: String(instance.url || '').trim(),
                db: String(instance.db || '').trim(),
                username: String(instance.username || '').trim(),
                rpc_transport: instance.rpc_transport || 'auto',
                password: '',
                password_env: instance.password_env || null
            };
        }

        async function testSavedInstance(instance) {
            if (testingInstances.value[instance.id]) return;
            testingInstances.value = { ...testingInstances.value, [instance.id]: true };
            const pendingResults = { ...instanceTestResults.value };
            delete pendingResults[instance.id];
            instanceTestResults.value = pendingResults;
            try {
                const response = await api('/api/instances/test', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify(instanceTestPayload(instance))
                });
                const data = await response.json().catch(() => ({}));
                instanceTestResults.value = {
                    ...instanceTestResults.value,
                    [instance.id]: data.ok
                        ? { ok: true, message: `${data.message} (${data.latency_ms} ms)` }
                        : { ok: false, message: data.error?.message || 'Connection test failed.' }
                };
            } catch (_) {
                instanceTestResults.value = {
                    ...instanceTestResults.value,
                    [instance.id]: { ok: false, message: 'Connection test failed.' }
                };
            } finally {
                const testing = { ...testingInstances.value };
                delete testing[instance.id];
                testingInstances.value = testing;
            }
        }

        async function saveInstance() {
            formError.value = '';
            const payload = { ...newInstance.value };
            delete payload.has_password;
            delete payload.credential_source;
            delete payload.policy_enabled;
            delete payload.capability_allow;
            delete payload.capability_deny;
            delete payload.scoped_policy_json;
            delete payload.confirm_empty_policy;
            payload.disabled_tools = (newInstance.value.disabled_tools || []).length ? newInstance.value.disabled_tools : null;
            payload.folder_id = payload.folder_id || null;
            if (newInstance.value.credential_source === 'environment') {
                if (!String(payload.password_env || '').trim()) return void (formError.value = 'Environment variable name is required.');
                payload.password = '';
                payload.password_env = payload.password_env.trim();
            } else {
                payload.password_env = null;
                if (!payload.password && (!newInstance.value.id || newInstance.value.password_env)) return void (formError.value = 'Enter a password or API key when switching to inline credentials.');
            }
            if (newInstance.value.policy_enabled) {
                let scopedPolicy;
                try { scopedPolicy = JSON.parse(newInstance.value.scoped_policy_json || '{}'); }
                catch (_) { return void (formError.value = 'Scoped policy must be valid JSON.'); }
                if (!scopedPolicy || Array.isArray(scopedPolicy) || typeof scopedPolicy !== 'object') return void (formError.value = 'Scoped policy must be a JSON object.');
                if (scopedPolicy.models && (Array.isArray(scopedPolicy.models) || typeof scopedPolicy.models !== 'object')) return void (formError.value = 'models must be a JSON object.');
                if (scopedPolicy.operations && (Array.isArray(scopedPolicy.operations) || typeof scopedPolicy.operations !== 'object')) return void (formError.value = 'operations must be a JSON object.');
                const conflicts = newInstance.value.capability_allow.filter(capability => newInstance.value.capability_deny.includes(capability));
                if (conflicts.length) return void (formError.value = `Capabilities cannot be both allowed and denied: ${conflicts.join(', ')}.`);
                const hasScopedRules = Object.keys(scopedPolicy.models || {}).length || Object.keys(scopedPolicy.operations || {}).length;
                const hasInstanceRules = newInstance.value.capability_allow.length || newInstance.value.capability_deny.length;
                if (!hasScopedRules && !hasInstanceRules && !newInstance.value.confirm_empty_policy) return void (formError.value = 'Confirm the empty policy before saving a deny-all configuration.');
                payload.permissions = { ...scopedPolicy, allow: newInstance.value.capability_allow, deny: newInstance.value.capability_deny };
            } else {
                payload.permissions = null;
            }
            const response = await api('/api/instances', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(payload) });
            if (!response.ok) return void (formError.value = 'Could not save this instance. Check all required fields.');
            showInstanceModal.value = false;
            await fetchConfig();
        }

        function openFolderModal(item = null) {
            formError.value = '';
            newFolder.value = item ? { ...item } : { id: '', name: '', description: '' };
            showFolderModal.value = true;
        }

        async function saveFolder() {
            formError.value = '';
            const response = await api('/api/folders', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(newFolder.value) });
            if (!response.ok) return void (formError.value = 'Could not save this folder. Check the name and try again.');
            showFolderModal.value = false;
            await fetchConfig();
        }

        const deleteFolder = id => remove(`/api/folders/${id}`, 'Delete this folder? Its instances will be ungrouped.');

        async function savePrompt() {
            formError.value = '';
            const response = await api('/api/prompts', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(newPrompt.value) });
            if (!response.ok) return void (formError.value = 'Could not save this prompt.');
            showPromptModal.value = false;
            await fetchConfig();
        }

        async function remove(url, message) {
            if (!confirm(message)) return;
            const response = await api(url, { method: 'DELETE' });
            if (response.ok) await fetchConfig();
        }

        const deleteInstance = id => remove(`/api/instances/${id}`, 'Delete this Odoo instance?');
        const deletePrompt = id => remove(`/api/prompts/${id}`, 'Delete this prompt?');
        async function toggleActive(id) { await api(`/api/instances/${id}/active`, { method: 'POST' }); await fetchConfig(); }
        async function updateGlobalMode(default_mode) { await api('/api/global-settings', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ ...config.value.global_settings, default_mode }) }); await fetchConfig(); }
        const getInstanceMode = inst => inst.mode && inst.mode !== 'inherit' ? inst.mode : (config.value.global_settings?.default_mode || 'crud');
        const displayMode = mode => mode === 'read_only' ? 'Read only' : 'Full access';
        function toggleCapability(listName, capability) {
            const values = newInstance.value[listName];
            const index = values.indexOf(capability);
            if (index >= 0) values.splice(index, 1);
            else {
                values.push(capability);
                const otherName = listName === 'capability_allow' ? 'capability_deny' : 'capability_allow';
                const otherIndex = newInstance.value[otherName].indexOf(capability);
                if (otherIndex >= 0) newInstance.value[otherName].splice(otherIndex, 1);
            }
        }
        function toggleDarkMode() { isDark.value = !isDark.value; localStorage.setItem('theme', isDark.value ? 'dark' : 'light'); document.documentElement.classList.toggle('light', !isDark.value); }

        onMounted(() => { document.documentElement.classList.toggle('light', !isDark.value); fetchVersion(); fetchConfig(); });
        return { isDark, authenticated, loginForm, loginError, formError, config, approvals, tools, serverVersion, instanceSearch, toolSearch, toolCapability, toolCapabilities, filteredTools, pageSize, instancePage, toolPage, promptPage, approvalPage, instancePaged, toolPaged, promptPaged, approvalPaged, toolsTotal, toolsEnabled, toolsDisabled, folderCount, ungroupedCount, toolStatsFor, setPage, setPageSize, activeCount, filteredInstances, showInstanceModal, showPromptModal, showFolderModal, testingConnection, connectionTest, testingInstances, instanceTestResults, newInstance, newPrompt, newFolder, folderFilter, foldersById, getFolderName, capabilities, login, logout, openInstanceModal, testInstanceConnection, testSavedInstance, openPromptModal, openFolderModal, saveInstance, saveFolder, deleteFolder, savePrompt, deleteInstance, deletePrompt, toggleActive, updateGlobalMode, getInstanceMode, displayMode, toggleCapability, toggleDarkMode, approveApproval, rejectApproval, approvalSummaryLines, setToolEnabled, toggleInstanceTool };
    }
}).mount('#app');
