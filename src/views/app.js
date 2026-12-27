const { createApp, ref, computed, onMounted, onBeforeUnmount, watch, nextTick } = Vue;
let selectSequence = 0;

const AdminSelect = {
    name: 'AdminSelect',
    props: {
        modelValue: { default: '' },
        options: { type: Array, default: () => [] },
        ariaLabel: { type: String, default: '' },
        disabled: { type: Boolean, default: false }
    },
    emits: ['update:modelValue'],
    setup(props, { emit }) {
        const uid = ++selectSequence;
        const root = ref(null);
        const trigger = ref(null);
        const menu = ref(null);
        const open = ref(false);
        const activeIndex = ref(-1);
        const selectedIndex = computed(() => props.options.findIndex(option => option.value === props.modelValue));
        const selectedOption = computed(() => {
            if (selectedIndex.value >= 0) return props.options[selectedIndex.value];
            return props.options[0];
        });
        const listboxId = `admin-select-${uid}-listbox`;
        const optionId = index => `admin-select-${uid}-option-${index}`;

        function scrollActiveIntoView() {
            nextTick(() => {
                const item = menu.value?.children[activeIndex.value];
                if (item) item.scrollIntoView({ block: 'nearest' });
            });
        }
        function openMenu() {
            if (props.disabled || open.value) return;
            open.value = true;
            activeIndex.value = selectedIndex.value >= 0 ? selectedIndex.value : 0;
            nextTick(() => {
                if (menu.value) menu.value.focus();
                scrollActiveIntoView();
            });
        }
        function close(refocusTrigger = false) {
            if (!open.value) return;
            open.value = false;
            if (refocusTrigger) {
                nextTick(() => {
                    if (trigger.value) trigger.value.focus();
                });
            }
        }
        function toggle() {
            if (props.disabled) return;
            if (open.value) close();
            else openMenu();
        }
        function selectOption(option) {
            if (!option) return;
            emit('update:modelValue', option.value);
            close(true);
        }
        function onDocumentPointerDown(event) {
            if (!open.value) return;
            if (root.value && !root.value.contains(event.target)) close();
        }
        function onFocusOut(event) {
            if (!open.value) return;
            const next = event.relatedTarget;
            if (!next || !root.value?.contains(next)) close();
        }
        function onTriggerKeydown(event) {
            if (props.disabled) return;
            if (event.key === 'ArrowDown' || event.key === 'ArrowUp' || event.key === 'Enter' || event.key === ' ') {
                event.preventDefault();
                openMenu();
                return;
            }
            if (event.key === 'Escape' && open.value) {
                event.preventDefault();
                event.stopPropagation();
                close();
            }
        }
        function onMenuKeydown(event) {
            const count = props.options.length;
            if (!count) {
                if (event.key === 'Escape' || event.key === 'Tab') {
                    if (event.key === 'Escape') {
                        event.preventDefault();
                        event.stopPropagation();
                        close(true);
                    } else {
                        close();
                    }
                }
                return;
            }
            const current = Math.max(0, Math.min(activeIndex.value, count - 1));
            if (event.key === 'ArrowDown') {
                event.preventDefault();
                activeIndex.value = (current + 1) % count;
                scrollActiveIntoView();
            } else if (event.key === 'ArrowUp') {
                event.preventDefault();
                activeIndex.value = (current - 1 + count) % count;
                scrollActiveIntoView();
            } else if (event.key === 'Home') {
                event.preventDefault();
                activeIndex.value = 0;
                scrollActiveIntoView();
            } else if (event.key === 'End') {
                event.preventDefault();
                activeIndex.value = count - 1;
                scrollActiveIntoView();
            } else if (event.key === 'Enter' || event.key === ' ') {
                event.preventDefault();
                selectOption(props.options[current]);
            } else if (event.key === 'Escape') {
                event.preventDefault();
                event.stopPropagation();
                close(true);
            }
        }

        watch(() => props.options, () => {
            if (open.value) activeIndex.value = selectedIndex.value >= 0 ? selectedIndex.value : 0;
        });
        onMounted(() => document.addEventListener('pointerdown', onDocumentPointerDown));
        onBeforeUnmount(() => document.removeEventListener('pointerdown', onDocumentPointerDown));

        return {
            root, trigger, menu, open, activeIndex, selectedOption, listboxId, optionId,
            toggle, selectOption, onFocusOut, onTriggerKeydown, onMenuKeydown
        };
    },
    template: `
        <div class="custom-select" :class="{ open, disabled }" ref="root" @focusout="onFocusOut">
            <button
                type="button"
                ref="trigger"
                class="control custom-select-trigger"
                role="combobox"
                aria-haspopup="listbox"
                :aria-expanded="open ? 'true' : 'false'"
                :aria-controls="listboxId"
                :aria-label="ariaLabel || undefined"
                :disabled="disabled"
                @click="toggle"
                @keydown="onTriggerKeydown"
            >
                <span class="custom-select-value">{{ selectedOption ? selectedOption.label : '' }}</span>
                <span class="select-chevron" aria-hidden="true">
                    <svg class="icon" viewBox="0 0 24 24"><use href="#i-chevron"></use></svg>
                </span>
            </button>
            <ul
                v-show="open"
                class="custom-select-menu"
                :id="listboxId"
                ref="menu"
                role="listbox"
                tabindex="-1"
                :aria-label="ariaLabel || undefined"
                :aria-activedescendant="activeIndex >= 0 ? optionId(activeIndex) : undefined"
                @keydown="onMenuKeydown"
            >
                <li
                    v-for="(option, index) in options"
                    :key="option.value"
                    :id="optionId(index)"
                    :title="option.label"
                    class="custom-select-option"
                    :class="{ selected: option.value === modelValue, active: index === activeIndex }"
                    role="option"
                    :aria-selected="option.value === modelValue ? 'true' : 'false'"
                    @click="selectOption(option)"
                    @mouseenter="activeIndex = index"
                    @mousedown.prevent="() => {}"
                >
                    <span class="custom-select-option-copy">
                        <span class="custom-select-option-label">{{ option.label }}</span>
                        <span v-if="option.description" class="custom-select-option-desc">{{ option.description }}</span>
                    </span>
                    <span v-if="option.value === modelValue" class="custom-select-option-check" aria-hidden="true">
                        <svg class="icon" viewBox="0 0 24 24"><use href="#i-check"></use></svg>
                    </span>
                </li>
            </ul>
        </div>
    `
};

const app = createApp({
    setup() {
        const isDark = ref(localStorage.getItem('theme') !== 'light');
        const authenticated = ref(false);
        const activeView = ref('overview');
        const sidebarCollapsed = ref(localStorage.getItem('odooSidebarCollapsed') === 'true');
        const mobileNavOpen = ref(false);
        const loginForm = ref({ username: '', password: '' });
        const loginError = ref('');
        const loggingIn = ref(false);
        const showLoginPassword = ref(false);
        const formError = ref('');
        const config = ref({ global_settings: { default_mode: 'crud' }, instances: [], folders: [], prompts: [] });
        const approvals = ref([]);
        const tools = ref([]);
        const serverVersion = ref('—');
        const profileInfo = ref({ username: '', credential_source: 'environment', active_sessions: 0, ui_bind: '', version: '' });
        const instanceSearch = ref('');
        const toolSearch = ref('');
        const toolCapability = ref('all');
        const showInstanceModal = ref(false);
        const showPromptModal = ref(false);
        const showFolderModal = ref(false);
        const testingConnection = ref(false);
        const savingInstance = ref(false);
        const connectionTest = ref(null);
        const testingInstances = ref({});
        const instanceTestResults = ref({});
        const testingAll = ref(false);
        const newInstance = ref({});
        const newPrompt = ref({});
        const newFolder = ref({});
        const instanceFold = ref({ tools: false, policy: false });
        const showInstancePassword = ref(false);
        const folderFilter = ref('');
        const storedPageSize = Number(localStorage.getItem('odooPageSize'));
        const pageSize = ref([20, 50, 100, 1000].includes(storedPageSize) ? storedPageSize : 20);
        const instancePage = ref(1);
        const toolPage = ref(1);
        const promptPage = ref(1);
        const approvalPage = ref(1);
        const decidingApprovals = ref({});
        const approvalError = ref('');
        const passwordForm = ref({ current: '', newPassword: '', confirmPassword: '' });
        const showCurrentPassword = ref(false);
        const showNewPassword = ref(false);
        const showConfirmPassword = ref(false);
        const updatingPassword = ref(false);
        const passwordError = ref('');
        const passwordMessage = ref('');
        const revokingSessions = ref(false);
        const sessionError = ref('');
        const instanceNameInput = ref(null);
        const folderNameInput = ref(null);
        const promptNameInput = ref(null);
        const capabilities = ['read', 'create', 'update', 'delete', 'workflow', 'financial', 'admin', 'approve'];
        let authGeneration = 0;

        const viewMetaMap = {
            overview: {
                group: 'Workspace',
                crumb: 'Overview',
                eyebrow: 'Configuration',
                title: 'Odoo workspace',
                subtitle: 'Manage connections, approvals, and tool access from one calm place.'
            },
            instances: {
                group: 'Workspace',
                crumb: 'Instances',
                eyebrow: 'Connections',
                title: 'Odoo instances',
                subtitle: 'Manage Odoo connections, credentials, default access, and per-instance tool scope.'
            },
            folders: {
                group: 'Workspace',
                crumb: 'Folders',
                eyebrow: 'Workspace',
                title: 'Folders',
                subtitle: 'Group Odoo instances by project, client, or environment.'
            },
            tools: {
                group: 'Tooling',
                crumb: 'Tool surface',
                eyebrow: 'Tooling',
                title: 'Tool surface',
                subtitle: 'Control global tool availability and review each tool capability.'
            },
            prompts: {
                group: 'Tooling',
                crumb: 'AI prompts',
                eyebrow: 'Reusable instructions',
                title: 'AI prompts',
                subtitle: 'Store reusable instructions exposed through MCP resources.'
            },
            approvals: {
                group: 'Safety',
                crumb: 'Approvals',
                eyebrow: 'Safety',
                title: 'Approval inbox',
                subtitle: 'Review high-risk mutation requests before they reach Odoo.'
            },
            profile: {
                group: 'Account',
                crumb: 'Profile',
                eyebrow: 'Account',
                title: 'Administrator profile',
                subtitle: 'Local administrator identity, sessions, and credential controls.'
            }
        };
        const currentViewMeta = computed(() => viewMetaMap[activeView.value] || viewMetaMap.overview);
        const globalDefaultMode = computed(() => config.value.global_settings?.default_mode || 'crud');
        const activeCount = computed(() => config.value.instances.filter(item => item.active).length);
        const inactiveCount = computed(() => config.value.instances.length - activeCount.value);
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
        const toolsPercent = computed(() => toolsTotal.value ? Math.round((toolsEnabled.value / toolsTotal.value) * 100) : 0);
        const toolsPreview = computed(() => tools.value.slice(0, 3));
        const toolCapabilitySummary = computed(() => {
            const counts = {};
            for (const tool of tools.value) {
                counts[tool.capability] = (counts[tool.capability] || 0) + 1;
            }
            return Object.entries(counts)
                .map(([capability, count]) => ({ capability, count }))
                .sort((left, right) => right.count - left.count || left.capability.localeCompare(right.capability));
        });
        const pendingApprovals = computed(() => approvals.value.filter(approval => approval.state === 'pending'));
        const pendingApprovalsCount = computed(() => pendingApprovals.value.length);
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
        const primaryInstance = computed(() => config.value.instances.find(instance => instance.active) || config.value.instances[0] || null);
        const primaryInstanceCapabilities = computed(() => {
            const instance = primaryInstance.value;
            if (!instance) return [];
            if (instance.permissions) {
                const deny = new Set(instance.permissions.deny || []);
                return (instance.permissions.allow || []).filter(capability => !deny.has(capability));
            }
            const mode = getInstanceMode(instance);
            if (mode === 'read_only') return ['read'];
            if (mode === 'crud') return ['read', 'create', 'update', 'delete'];
            return [];
        });
        const primaryInstanceHasScopedRules = computed(() => {
            const permissions = primaryInstance.value?.permissions;
            if (!permissions) return false;
            return Object.keys(permissions.models || {}).length > 0 || Object.keys(permissions.operations || {}).length > 0;
        });
        const folderOptions = computed(() => [
            { value: '', label: 'Ungrouped' },
            ...(config.value.folders || []).map(folder => ({
                value: folder.id,
                label: `${folder.name} (${folderCount(folder.id)})`
            }))
        ]);
        const folderFilterOptions = computed(() => [
            { value: '', label: 'All folders' },
            { value: '__none__', label: 'Ungrouped' },
            ...(config.value.folders || []).map(folder => ({
                value: folder.id,
                label: `${folder.name} (${folderCount(folder.id)})`
            }))
        ]);
        const modeOptions = [
            { value: 'crud', label: 'Default: Full access' },
            { value: 'read_only', label: 'Default: Read only' }
        ];
        const pageSizeOptions = [
            { value: 20, label: '20 rows' },
            { value: 50, label: '50 rows' },
            { value: 100, label: '100 rows' },
            { value: 1000, label: 'Max (1000)' }
        ];
        const rpcTransportOptions = [
            {
                value: 'auto',
                label: 'Auto — JSON-2 for Odoo 19+',
                description: 'Detect the Odoo version and fall back to JSON-RPC when needed.'
            },
            {
                value: 'jsonrpc',
                label: 'JSON-RPC — legacy compatibility',
                description: 'Legacy compatibility transport.'
            },
            {
                value: 'json2',
                label: 'JSON-2 — API key',
                description: 'Bearer API key, required for future Odoo versions.'
            }
        ];
        const toolCapabilityOptions = computed(() => [
            { value: 'all', label: 'All capabilities' },
            ...toolCapabilities.value.map(capability => ({ value: capability, label: capability }))
        ]);
        const selectedPageSize = computed({
            get: () => pageSize.value,
            set: value => setPageSize(value)
        });
        const selectedGlobalMode = computed({
            get: () => globalDefaultMode.value,
            set: value => {
                if (value !== globalDefaultMode.value) updateGlobalMode(value);
            }
        });
        const userInitials = computed(() => initials(profileInfo.value.username || loginForm.value.username || 'admin'));
        const uiBind = computed(() => profileInfo.value.ui_bind || '127.0.0.1:3333');
        const credentialSourceLabel = computed(() => profileInfo.value.credential_source === 'stored' ? 'Stored password hash' : 'Environment variable');
        const credentialSourceShort = computed(() => profileInfo.value.credential_source === 'stored' ? 'Stored hash' : 'Environment');
        const credentialSourceSub = computed(() => profileInfo.value.credential_source === 'stored' ? 'Salted hash stored locally' : 'ODOO_MCP_UI_PASSWORD fallback');
        const activeSessionsLabel = computed(() => {
            const count = Number(profileInfo.value.active_sessions || 0);
            return `${count} active ${count === 1 ? 'session' : 'sessions'}`;
        });
        const passwordStrength = computed(() => {
            const value = String(passwordForm.value.newPassword || '');
            if (!value) return { score: 0, label: 'Minimum 12 characters', weak: true };
            let variety = 0;
            if (/[a-z]/.test(value)) variety += 1;
            if (/[A-Z]/.test(value)) variety += 1;
            if (/\d/.test(value)) variety += 1;
            if (/[^A-Za-z0-9]/.test(value)) variety += 1;
            let score = value.length >= 12 ? 2 : 1;
            if (value.length >= 16) score += 1;
            if (variety >= 3) score += 1;
            score = Math.max(1, Math.min(4, score));
            const label = score >= 4 ? 'Strong' : score === 3 ? 'Good' : score === 2 ? 'Fair' : 'Weak';
            return { score, label, weak: score <= 2 };
        });
        const instanceFormStatus = computed(() => {
            if (testingConnection.value) return { label: 'Testing connection…', cls: 'amber', dot: false };
            const test = connectionTest.value;
            if (test?.ok) return { label: 'Connection verified', cls: 'green', dot: true };
            if (test) return { label: 'Connection failed', cls: 'danger', dot: false };
            if (newInstance.value.id) {
                return {
                    label: newInstance.value.active ? 'Active instance' : 'Inactive instance',
                    cls: newInstance.value.active ? 'green' : '',
                    dot: !!newInstance.value.active
                };
            }
            return { label: 'Not tested yet', cls: '', dot: false };
        });

        function initials(value) {
            const clean = String(value || '').trim();
            if (!clean) return 'OM';
            const parts = clean.split(/\s+/).filter(Boolean);
            if (parts.length >= 2) return `${parts[0][0]}${parts[1][0]}`.toUpperCase();
            return clean.slice(0, 2).toUpperCase();
        }
        function instanceInitial(instance) {
            const name = String(instance?.name || '').trim();
            return name ? name[0].toUpperCase() : 'O';
        }
        function transportLabel(value) {
            if (value === 'jsonrpc') return 'JSON-RPC';
            if (value === 'json2') return 'JSON-2';
            return 'Auto transport';
        }
        function getInstanceMode(instance) {
            return instance.mode && instance.mode !== 'inherit'
                ? instance.mode
                : (config.value.global_settings?.default_mode || 'crud');
        }
        function displayMode(mode) {
            return mode === 'read_only' ? 'Read only' : 'Full access';
        }
        function toolIconId(capability) {
            const icons = {
                read: 'i-search',
                create: 'i-plus',
                update: 'i-edit',
                delete: 'i-trash',
                workflow: 'i-bolt',
                financial: 'i-activity',
                admin: 'i-sliders',
                approve: 'i-shield'
            };
            return icons[capability] || 'i-tool';
        }
        function formatTimestamp(value) {
            const numeric = Number(value);
            if (!Number.isFinite(numeric) || numeric <= 0) return '—';
            const date = new Date(numeric > 1e12 ? numeric : numeric * 1000);
            if (Number.isNaN(date.getTime())) return String(value);
            return date.toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' });
        }
        function clockLabel(value = Date.now()) {
            const date = new Date(value);
            if (Number.isNaN(date.getTime())) return 'just now';
            return date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
        }
        function humanizeToken(value) {
            return String(value || '').replace(/_/g, ' ').replace(/\b\w/g, character => character.toUpperCase());
        }
        function approvalTitle(approval) {
            return `${humanizeToken(approval.operation_kind || 'mutation')} · ${approval.model || 'Odoo record'}`;
        }
        function approvalRecordLabel(approval) {
            const count = Number(approval.summary?.record_count || 0);
            const ids = Array.isArray(approval.summary?.record_ids) ? approval.summary.record_ids : [];
            if (!count) return approval.summary?.workflow ? `Workflow: ${approval.summary.workflow}` : 'Records: —';
            const shown = ids.length ? ` [${ids.join(', ')}${count > ids.length ? ', …' : ''}]` : '';
            return `Records: ${count}${shown}`;
        }
        function riskClass(level) {
            const normalized = String(level || 'low').toLowerCase();
            return ['low', 'medium', 'high', 'critical'].includes(normalized)
                ? `approval-risk-${normalized}`
                : 'approval-risk-low';
        }
        function approvalStateClass(state) {
            if (state === 'approved') return 'green';
            if (state === 'rejected') return 'danger';
            if (state === 'pending' || state === 'expired') return 'amber';
            return '';
        }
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

        function setView(view) {
            if (!view || !viewMetaMap[view]) return;
            activeView.value = view;
            mobileNavOpen.value = false;
            if (view === 'approvals') fetchApprovals();
            else if (view === 'tools') fetchTools();
            else if (view === 'profile') fetchProfile();
        }
        function toggleSidebar() {
            sidebarCollapsed.value = !sidebarCollapsed.value;
            localStorage.setItem('odooSidebarCollapsed', String(sidebarCollapsed.value));
        }
        function toggleDarkMode() {
            isDark.value = !isDark.value;
            localStorage.setItem('theme', isDark.value ? 'dark' : 'light');
            document.documentElement.classList.toggle('light', !isDark.value);
        }

        async function api(url, options = {}) {
            const generation = authGeneration;
            const response = await fetch(url, options);
            if (response.status === 401 && generation === authGeneration && !loggingIn.value) {
                authenticated.value = false;
            }
            return response;
        }

        async function fetchVersion() {
            const response = await fetch('/api/version');
            if (response.ok) serverVersion.value = (await response.json()).version;
        }

        async function fetchConfig() {
            const response = await api('/api/config');
            if (!response.ok) return;
            config.value = await response.json();
            instanceTestResults.value = {};
            authenticated.value = true;
            await Promise.all([fetchApprovals(), fetchTools(), fetchProfile()]);
        }

        async function fetchTools() {
            const response = await api('/api/tools');
            if (!response.ok) return;
            const data = await response.json().catch(() => ({}));
            if (Array.isArray(data.tools)) tools.value = data.tools;
        }

        async function setToolEnabled(name, enabled) {
            const disabled = new Set(tools.value.filter(tool => !tool.enabled).map(tool => tool.name));
            if (enabled) disabled.delete(name);
            else disabled.add(name);
            const response = await api('/api/tools', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ disabled: [...disabled] })
            });
            if (response.ok) await fetchTools();
        }

        async function fetchProfile() {
            const response = await api('/api/profile');
            if (!response.ok) return;
            const data = await response.json().catch(() => null);
            if (!data) return;
            profileInfo.value = {
                username: data.username || '',
                credential_source: data.credential_source || 'environment',
                active_sessions: Number(data.active_sessions || 0),
                ui_bind: data.ui_bind || '',
                version: data.version || ''
            };
        }

        async function fetchApprovals() {
            const response = await api('/api/approvals');
            if (!response.ok) return;
            const data = await response.json().catch(() => ({}));
            if (data.error) approvalError.value = String(data.error);
            else if (Array.isArray(data.approvals)) approvalError.value = '';
            if (Array.isArray(data.approvals)) approvals.value = data.approvals;
        }

        async function decideApproval(id, decision) {
            if (decidingApprovals.value[id]) return;
            approvalError.value = '';
            decidingApprovals.value = { ...decidingApprovals.value, [id]: true };
            try {
                const response = await api(`/api/approvals/${id}/${decision}`, { method: 'POST' });
                if (!response.ok) {
                    const data = await response.json().catch(() => ({}));
                    approvalError.value = data.error?.message || data.error || `Could not ${decision} this request.`;
                    return;
                }
                await fetchApprovals();
            } catch (_) {
                approvalError.value = 'Could not reach the admin server.';
            } finally {
                const pending = { ...decidingApprovals.value };
                delete pending[id];
                decidingApprovals.value = pending;
            }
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

        async function login() {
            loginError.value = '';
            loggingIn.value = true;
            try {
                const response = await api('/api/login', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify(loginForm.value)
                });
                if (!response.ok) {
                    loginError.value = 'Invalid username or password.';
                    return;
                }
                authGeneration += 1;
                loginForm.value.password = '';
                showLoginPassword.value = false;
                activeView.value = 'overview';
                await fetchConfig();
            } catch (_) {
                loginError.value = 'Could not reach the admin server.';
            } finally {
                loggingIn.value = false;
            }
        }

        async function logout() {
            try {
                await api('/api/logout', { method: 'POST' });
            } catch (_) {
                // Local sign-out still applies when the server is unreachable.
            } finally {
                authGeneration += 1;
                authenticated.value = false;
                activeView.value = 'overview';
                clearSessionState();
            }
        }

        function clearSessionState() {
            showInstanceModal.value = false;
            showFolderModal.value = false;
            showPromptModal.value = false;
            mobileNavOpen.value = false;
            resetPasswordForm();
            sessionError.value = '';
            approvalError.value = '';
            profileInfo.value = { username: '', credential_source: 'environment', active_sessions: 0, ui_bind: '', version: '' };
        }

        function resetPasswordForm() {
            passwordForm.value = { current: '', newPassword: '', confirmPassword: '' };
            showCurrentPassword.value = false;
            showNewPassword.value = false;
            showConfirmPassword.value = false;
            passwordError.value = '';
            passwordMessage.value = '';
        }

        async function changePassword() {
            passwordError.value = '';
            passwordMessage.value = '';
            const { current, newPassword, confirmPassword } = passwordForm.value;
            if (!current) {
                passwordError.value = 'Enter your current password.';
                return;
            }
            if (newPassword.length < 12 || newPassword.length > 256) {
                passwordError.value = 'New password must be between 12 and 256 characters.';
                return;
            }
            if (newPassword === current) {
                passwordError.value = 'New password must be different from the current password.';
                return;
            }
            if (newPassword !== confirmPassword) {
                passwordError.value = 'New password and confirmation do not match.';
                return;
            }
            updatingPassword.value = true;
            try {
                const response = await api('/api/profile/password', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({ current_password: current, new_password: newPassword })
                });
                const data = await response.json().catch(() => ({}));
                if (!response.ok) {
                    passwordError.value = data.error?.message || 'Could not update the password.';
                    return;
                }
                passwordForm.value = { current: '', newPassword: '', confirmPassword: '' };
                showCurrentPassword.value = false;
                showNewPassword.value = false;
                showConfirmPassword.value = false;
                passwordMessage.value = data.message || 'Password updated.';
                await fetchProfile();
            } catch (_) {
                passwordError.value = 'Could not reach the admin server.';
            } finally {
                updatingPassword.value = false;
            }
        }

        async function revokeAllSessions() {
            sessionError.value = '';
            if (!window.confirm('Sign out all sessions, including this one?')) return;
            revokingSessions.value = true;
            try {
                const response = await api('/api/profile/sessions', { method: 'DELETE' });
                const data = await response.json().catch(() => ({}));
                if (!response.ok) {
                    sessionError.value = data.error?.message || 'Could not sign out all sessions.';
                    return;
                }
                authGeneration += 1;
                authenticated.value = false;
                activeView.value = 'overview';
                clearSessionState();
            } catch (_) {
                sessionError.value = 'Could not reach the admin server.';
            } finally {
                revokingSessions.value = false;
            }
        }

        function openInstanceModal(item = null) {
            formError.value = '';
            connectionTest.value = null;
            testingConnection.value = false;
            savingInstance.value = false;
            showInstancePassword.value = false;
            instanceFold.value = { tools: false, policy: false };
            const permissions = item?.permissions;
            const scopedPolicy = permissions
                ? { models: permissions.models || {}, operations: permissions.operations || {} }
                : { models: {}, operations: {} };
            newInstance.value = item
                ? {
                    ...item,
                    password: '',
                    folder_id: item.folder_id || '',
                    disabled_tools: [...(item.disabled_tools || [])],
                    mode: item.mode || 'inherit',
                    credential_source: item.password_env ? 'environment' : 'inline',
                    policy_enabled: !!permissions,
                    capability_allow: [...(permissions?.allow || [])],
                    capability_deny: [...(permissions?.deny || [])],
                    scoped_policy_json: JSON.stringify(scopedPolicy, null, 2),
                    confirm_empty_policy: false
                }
                : {
                    id: '',
                    name: '',
                    url: '',
                    db: '',
                    username: '',
                    password: '',
                    password_env: '',
                    active: false,
                    rpc_transport: 'auto',
                    folder_id: '',
                    disabled_tools: [],
                    mode: 'inherit',
                    credential_source: 'environment',
                    policy_enabled: false,
                    capability_allow: [],
                    capability_deny: [],
                    scoped_policy_json: JSON.stringify(scopedPolicy, null, 2),
                    confirm_empty_policy: false
                };
            showInstanceModal.value = true;
            nextTick(() => {
                if (instanceNameInput.value) instanceNameInput.value.focus();
            });
        }

        function closeInstanceModal() {
            if (savingInstance.value) return;
            showInstanceModal.value = false;
        }

        function toggleInstanceTool(name) {
            const values = newInstance.value.disabled_tools;
            const index = values.indexOf(name);
            if (index >= 0) values.splice(index, 1);
            else values.push(name);
        }

        function setPolicyEnabled(enabled) {
            newInstance.value.policy_enabled = !!enabled;
            newInstance.value.confirm_empty_policy = false;
        }

        function openPromptModal(item = null) {
            formError.value = '';
            newPrompt.value = item ? { ...item } : { id: '', name: '', content: '' };
            showPromptModal.value = true;
            nextTick(() => {
                if (promptNameInput.value) promptNameInput.value.focus();
            });
        }

        function openFolderModal(item = null) {
            formError.value = '';
            newFolder.value = item ? { ...item } : { id: '', name: '', description: '' };
            showFolderModal.value = true;
            nextTick(() => {
                if (folderNameInput.value) folderNameInput.value.focus();
            });
        }

        function instanceFormTestPayload() {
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
            const payload = instanceFormTestPayload();
            if (!payload.url || !payload.db || !payload.username) {
                formError.value = 'URL, database, and username are required to test the connection.';
                return;
            }
            if (newInstance.value.credential_source === 'environment' && !payload.password_env) {
                formError.value = 'Environment variable name is required.';
                return;
            }
            if (newInstance.value.credential_source === 'inline' && !payload.password && (!newInstance.value.id || newInstance.value.password_env)) {
                formError.value = 'Enter a password or API key to test this connection.';
                return;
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
                    connectionTest.value = {
                        ok: true,
                        message: `${data.message} (${data.latency_ms} ms)`,
                        latencyMs: Number(data.latency_ms || 0),
                        serverVersion: data.server_version || '',
                        transport: data.rpc_transport || payload.rpc_transport
                    };
                } else {
                    connectionTest.value = { ok: false, message: data.error?.message || 'Connection test failed.' };
                }
            } catch (_) {
                connectionTest.value = { ok: false, message: 'Connection test failed.' };
            } finally {
                testingConnection.value = false;
            }
        }

        function savedInstanceTestPayload(instance) {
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
                    body: JSON.stringify(savedInstanceTestPayload(instance))
                });
                const data = await response.json().catch(() => ({}));
                instanceTestResults.value = {
                    ...instanceTestResults.value,
                    [instance.id]: data.ok
                        ? {
                            ok: true,
                            message: `${data.message} (${data.latency_ms} ms)`,
                            latencyMs: Number(data.latency_ms || 0),
                            serverVersion: data.server_version || '',
                            timeLabel: clockLabel()
                        }
                        : {
                            ok: false,
                            message: data.error?.message || 'Connection test failed.',
                            timeLabel: clockLabel()
                        }
                };
            } catch (_) {
                instanceTestResults.value = {
                    ...instanceTestResults.value,
                    [instance.id]: { ok: false, message: 'Connection test failed.', timeLabel: clockLabel() }
                };
            } finally {
                const testing = { ...testingInstances.value };
                delete testing[instance.id];
                testingInstances.value = testing;
            }
        }

        async function testAllInstances() {
            if (testingAll.value || !config.value.instances.length) return;
            testingAll.value = true;
            try {
                for (const instance of config.value.instances) {
                    await testSavedInstance(instance);
                }
            } finally {
                testingAll.value = false;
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
            savingInstance.value = true;
            try {
                const response = await api('/api/instances', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify(payload)
                });
                if (!response.ok) return void (formError.value = 'Could not save this instance. Check all required fields.');
                showInstanceModal.value = false;
                await fetchConfig();
            } catch (_) {
                formError.value = 'Could not reach the admin server.';
            } finally {
                savingInstance.value = false;
            }
        }

        async function saveFolder() {
            formError.value = '';
            const response = await api('/api/folders', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify(newFolder.value)
            });
            if (!response.ok) return void (formError.value = 'Could not save this folder. Check the name and try again.');
            showFolderModal.value = false;
            await fetchConfig();
        }

        const deleteFolder = id => remove(`/api/folders/${id}`, 'Delete this folder? Its instances will be ungrouped.');

        async function savePrompt() {
            formError.value = '';
            const response = await api('/api/prompts', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify(newPrompt.value)
            });
            if (!response.ok) return void (formError.value = 'Could not save this prompt.');
            showPromptModal.value = false;
            await fetchConfig();
        }

        async function remove(url, message) {
            if (!window.confirm(message)) return;
            const response = await api(url, { method: 'DELETE' });
            if (response.ok) await fetchConfig();
        }

        const deleteInstance = id => remove(`/api/instances/${id}`, 'Delete this Odoo instance?');
        const deletePrompt = id => remove(`/api/prompts/${id}`, 'Delete this prompt?');

        async function toggleActive(id) {
            await api(`/api/instances/${id}/active`, { method: 'POST' });
            await fetchConfig();
        }

        async function updateGlobalMode(default_mode) {
            const previous = globalDefaultMode.value;
            config.value = {
                ...config.value,
                global_settings: { ...config.value.global_settings, default_mode }
            };
            try {
                const response = await api('/api/global-settings', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({ ...config.value.global_settings, default_mode })
                });
                if (!response.ok) {
                    config.value = {
                        ...config.value,
                        global_settings: { ...config.value.global_settings, default_mode: previous }
                    };
                    return;
                }
                await fetchConfig();
            } catch (_) {
                config.value = {
                    ...config.value,
                    global_settings: { ...config.value.global_settings, default_mode: previous }
                };
            }
        }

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

        function handleKeydown(event) {
            if (event.key !== 'Escape') return;
            if (showInstanceModal.value) closeInstanceModal();
            else if (showFolderModal.value) showFolderModal.value = false;
            else if (showPromptModal.value) showPromptModal.value = false;
            else if (mobileNavOpen.value) mobileNavOpen.value = false;
        }

        onMounted(() => {
            document.documentElement.classList.toggle('light', !isDark.value);
            window.addEventListener('keydown', handleKeydown);
            fetchVersion();
            fetchConfig();
        });
        onBeforeUnmount(() => {
            window.removeEventListener('keydown', handleKeydown);
        });

        return {
            isDark, authenticated, activeView, sidebarCollapsed, mobileNavOpen,
            loginForm, loginError, loggingIn, showLoginPassword, formError,
            config, approvals, tools, serverVersion, profileInfo,
            instanceSearch, toolSearch, toolCapability, toolCapabilities,
            showInstanceModal, showPromptModal, showFolderModal,
            testingConnection, savingInstance, connectionTest, testingInstances, instanceTestResults, testingAll,
            newInstance, newPrompt, newFolder, instanceFold, showInstancePassword,
            folderFilter, pageSize, instancePage, toolPage, promptPage, approvalPage,
            decidingApprovals, approvalError,
            passwordForm, showCurrentPassword, showNewPassword, showConfirmPassword,
            updatingPassword, passwordError, passwordMessage, revokingSessions, sessionError,
            instanceNameInput, folderNameInput, promptNameInput,
            capabilities, currentViewMeta, globalDefaultMode, activeCount, inactiveCount,
            filteredInstances, filteredTools, instancePaged, toolPaged, promptPaged, approvalPaged,
            toolsTotal, toolsEnabled, toolsDisabled, toolsPercent, toolsPreview, toolCapabilitySummary,
            pendingApprovals, pendingApprovalsCount, folderCount, ungroupedCount, toolStatsFor,
            primaryInstance, primaryInstanceCapabilities, primaryInstanceHasScopedRules,
            folderOptions, folderFilterOptions, modeOptions, pageSizeOptions, rpcTransportOptions,
            toolCapabilityOptions, selectedPageSize, selectedGlobalMode,
            userInitials, uiBind, credentialSourceLabel, credentialSourceShort, credentialSourceSub, activeSessionsLabel,
            passwordStrength, instanceFormStatus,
            getFolderName, getInstanceMode, displayMode, transportLabel, toolIconId,
            instanceInitial, formatTimestamp, approvalTitle, approvalRecordLabel, riskClass, approvalStateClass,
            approvalSummaryLines, setPage, setPageSize, setView, toggleSidebar, toggleDarkMode,
            fetchConfig, fetchTools, fetchProfile, fetchApprovals, setToolEnabled,
            approveApproval, rejectApproval, login, logout,
            resetPasswordForm, changePassword, revokeAllSessions,
            openInstanceModal, closeInstanceModal, toggleInstanceTool, setPolicyEnabled, toggleCapability,
            testInstanceConnection, testSavedInstance, testAllInstances, saveInstance,
            openPromptModal, openFolderModal, saveFolder, deleteFolder, savePrompt, deletePrompt,
            deleteInstance, toggleActive, updateGlobalMode
        };
    }
});
app.component('admin-select', AdminSelect);
app.mount('#app');
