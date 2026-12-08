-- Shared API-1 helpers, bundled into each immutable package source.
local function norm(s) return (s or ''):gsub('^%s+',''):gsub('%s+$',''):gsub('%s+',' '):upper() end
local function contains(xs,v) for _,x in ipairs(xs) do if x==v then return true end end return false end
local function count(xs) local n=0;for _ in pairs(xs) do n=n+1 end;return n end
local function valid_call(s) return #s>=3 and #s<=13 and s:find('%d')~=nil and not s:find('[^A-Z0-9/]') end
local function fd_class(s) local n,c=s:match('^(%+?%d+)([A-F])$'); n=tonumber(n); if n and n>0 and n<=99 then return n,c end end
local function serial(s)
    if not s or s=='' or s:find('[^0-9]') then return false end
    s=s:gsub('^0+','');return #s>0 and (#s<20 or (#s==20 and s<='18446744073709551615'))
end
local function locations(s) local xs={};for v in (s or ''):gmatch('[^/+,]+') do v=norm(v);if v~='' then xs[#xs+1]=v end end;return xs end
local function time(q) return q.occurred_at*1000000000+q.occurred_at_nanos end
local function mode(q)
    local m=q.normalized_mode
    if q.mode_kind=='other' and m~='FM' and m~='AM' and m~='FT8' and m~='FT4' and m~='RTTY' and m~='PSK31' then return nil end
    if m=='USB' or m=='LSB' or m=='FM' or m=='AM' then return 'PH' end
    if m=='CW' then return 'CW' end
    if m=='DATA' or m=='FT8' or m=='FT4' or m=='RTTY' or m=='PSK31' then return 'DG' end
end
local function band(q,d) for _,b in ipairs(d.bands) do if q.frequency_hz>=b[2] and q.frequency_hz<=b[3] then return b[1] end end end
local function issue(code,message,id,review,score,export)
    return {code=code,message=message,contact_id=id,needs_review=review or false,blocks_score=score or false,blocks_export=export or false}
end
local function check(issues,code,q,d)
    local spec=d.issues[code]
    issues[#issues+1]=issue(code,spec.message,q.id,spec.review,spec.score,spec.export)
end
local function setting_error(message,unsupported) return {issue(unsupported and 'unsupported' or 'settings',message,nil,true,true,true)} end
local function common_settings(c,d)
    if c.year~=2026 or c.rules_version~=d.rules_version or c.rules_source~=d.rules_source then return setting_error('Only 2026 rules are available.',true) end
    if not valid_call(c.callsign) then return setting_error('Enter a valid station callsign.') end
    if #c.operators==0 or not valid_call(c.logger) then return setting_error('Enter valid operator and logger callsigns.') end
    local seen={}
    for _,op in ipairs(c.operators) do if not valid_call(op) then return setting_error('Enter valid operator and logger callsigns.') end end
    for _,op in ipairs(c.operators) do if seen[op] then return setting_error('Each operator should be listed once.') end;seen[op]=true end
    if c.power_watts<1 or c.power_watts>1500 then return setting_error('Enter power from 1 to 1500 W.') end
    for _,field in ipairs({'name','email','address','club'}) do
        local text=c[field];local label=({name='Name',email='Email',address='Postal address',club='Club'})[field]
        if text:find('[\r\n]') then return setting_error(label..': use a single line.') end
        if d.cqp and text:find('[\128-\255]') then return setting_error(label..': Cabrillo requires ASCII characters.') end
    end
end
local function common_contact(c,q,d,issues)
    if not valid_call(q.normalized_callsign) then check(issues,'invalid_callsign',q,d) end
    if q.normalized_callsign==c.callsign then check(issues,'self_contact',q,d) end
    if q.uncertain then check(issues,'uncertain_copy',q,d) end
    if not mode(q) then check(issues,'unsupported_mode',q,d) end
    if band(q,d)~=q.band then check(issues,'frequency_band',q,d) end
    if time(q)<d.start or time(q)>=d.finish then check(issues,'event_dates',q,d) end
end
local function field(key,label,example,kind)
    return {key=key,label=label,example=example,kind=kind or 'text',required=true,help='',choices={}}
end
local function description(d)
    return {title=d.title, setup_fields={field('callsign','Station callsign','W1AW'),field('category',d.cqp and 'Category' or 'Class',d.cqp and 'SO' or '2A'),field('location',d.cqp and 'Location' or 'Section',d.cqp and 'SCLA' or 'SCV')},
        sent_fields={field(d.cqp and 'serial' or 'class',d.cqp and 'Serial' or 'Class',''),field(d.cqp and 'location' or 'section',d.cqp and 'Location' or 'Section','')},
        received_fields={field(d.cqp and 'serial' or 'class',d.cqp and 'Serial' or 'Class',d.cqp and '123' or '2A'),field(d.cqp and 'location' or 'section',d.cqp and 'Location' or 'Section',d.cqp and 'SCLA' or 'SCV')},
        serial_required=d.cqp,exports={d.cqp and 'cabrillo' or 'worksheet','adif'}}
end
local function duplicate_key(q,d,loc)
    local county=d.cqp and d.counties[loc] and loc or ''
    return {q.normalized_callsign,q.band,mode(q),county}
end
local function preview_keys(input,d)
    local q=input.contact
    if q.normalized_callsign=='' or not mode(q) then return {} end
    local keys={}
    local locs=d.cqp and locations(q.normalized_received.location) or {''}
    for _,loc in ipairs(locs) do keys[#keys+1]=duplicate_key(q,d,loc) end
    return keys
end
local function evaluate(input,d,validate,contact_checks,finish)
    local c,report=input.settings,input.report
    local result={contacts={},issues={},exports={}}
    local totals={credited_qsos=0,points=0,multiplier=0,bonus=0,total=0}
    result.score=totals
    local errors=validate(c,d)
    if #errors>0 then
        for _,e in ipairs(errors) do result.issues[#result.issues+1]=issue(e.code,(e.code=='unsupported' and 'unsupported schema, format, or resolver: ' or 'invalid data: ')..e.message,nil,true,true,true) end
    end
    local seen,mults,operators={},{},{}
    local context={seen=seen,mults=mults,operators=operators}
    if #errors==0 and d.cqp and not (d.counties[c.location] or d.us[c.location]) then
        for _,q in ipairs(input.contacts) do if q.mode_kind=='cw' then result.issues[#result.issues+1]=issue('local_cw','Check local CW frequency limits. Only US limits are checked automatically.');break end end
    end
    for _,q in ipairs(input.contacts) do
        local row={contact_id=q.id,duplicate=false,credits=0,points=0,duplicate_keys={},multiplier_keys={}}
        result.contacts[#result.contacts+1]=row
        if #errors==0 then
            if q.conflicted then result.issues[#result.issues+1]=issue('conflict','This contact has conflicting edits.',q.id,true,true,true)
            elseif q.excluded then result.issues[#result.issues+1]=issue('excluded','Not scored by choice.',q.id)
            else
                local issues={};common_contact(c,q,d,issues);contact_checks(c,q,d,issues)
                local blocked=false
                for _,i in ipairs(issues) do result.issues[#result.issues+1]=i;blocked=blocked or i.blocks_score end
                if not blocked then
                    local locs=d.cqp and locations(q.normalized_received.location) or {''}
                    for _,loc in ipairs(locs) do
                        local key=duplicate_key(q,d,loc)
                        row.duplicate_keys[#row.duplicate_keys+1]=key
                        local encoded=table.concat(key,'\31')
                        if not seen[encoded] then
                            seen[encoded]=true;row.credits=row.credits+1
                            if d.cqp then
                                local mult=loc
                                if d.counties[c.location] then
                                    if d.counties[loc] then mult='CA' elseif loc=='DX' then mult=nil end
                                end
                                if mult then mults[mult]=true;row.multiplier_keys[#row.multiplier_keys+1]=mult end
                            end
                        end
                    end
                    if row.credits==0 then row.duplicate=true
                    else
                        row.points=row.credits*(d.cqp and 3 or (mode(q)=='PH' and 1 or 2))
                        totals.credited_qsos=totals.credited_qsos+row.credits;totals.points=totals.points+row.points
                        if d.cqp and q.sent.operator then
                            local op=q.sent.operator;operators[op]=true
                            if c.category=='MS' then
                                if context.last_op and context.last_op~=op and time(q)<context.op_start+600*1000000000 then result.issues[#result.issues+1]=issue('operator_ten_minutes','MS operator changed before the 10-minute minimum.',q.id,true,false,true) end
                                if context.last_op~=op then context.last_op=op;context.op_start=time(q) end
                            end
                        end
                    end
                end
            end
        end
    end
    if #errors==0 then finish(c,input.contacts,report,d,result,context) end
    totals.total=totals.points*totals.multiplier+totals.bonus
    return result
end
