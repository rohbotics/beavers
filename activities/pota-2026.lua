-- POTA activator rules snapshot 2026-11-12. One activated reference/location per log.
-- UTC-day progress is an estimate, not confirmation of an upload or park access.
local function park(s) return s:match('^[A-Z][A-Z0-9]*%-%d%d%d%d%d*$')~=nil end
local function parks(s)
    local result={};local seen={}
    if s=='' then return {''} end
    for ref in (s..','):gmatch('(.-)[,+]') do
        ref=norm(ref)
        if not park(ref) or seen[ref] then return nil end
        seen[ref]=true;result[#result+1]=ref
    end
    return #result>0 and result or nil
end
local function radio_mode(q)
    if q.mode_kind=='usb' or q.mode_kind=='lsb' then return 'SSB' end
    if q.mode_kind=='cw' then return 'CW' end
    if contains({'FM','AM','FT8','FT4','RTTY','PSK31'},q.normalized_mode) then return q.normalized_mode end
end
local function validate(c,d)
    if c.year~=2026 or c.rules_version~=d.rules_version or c.rules_source~=d.rules_source then return setting_error("This log requires the retained November 2026 POTA rules snapshot.",true) end
    if not valid_call(c.callsign) then return setting_error('Enter a valid station callsign.') end
    if not park(c.location) then return setting_error('Enter one park reference, such as US-0005.') end
    if #c.operators==0 or not valid_call(c.logger) then return setting_error('Enter valid operator and logger callsigns.') end
    local seen={}
    for _,op in ipairs(c.operators) do
        if not valid_call(op) then return setting_error('Enter valid operator and logger callsigns.') end
        if seen[op] then return setting_error('Each operator should be listed once.') end
        seen[op]=true
    end
    if c.station_region~='' and not c.station_region:match('^[A-Z0-9%-]+$') then return setting_error('Use a state/province code, such as CA, or leave it blank.') end
    return {}
end
local function checks(c,q,d)
    local issues={}
    local function add(code,message,block) issues[#issues+1]=issue(code,message,q.id,true,block,block) end
    if not valid_call(q.normalized_callsign) then add('pota.callsign','Check the callsign.',true) end
    if q.normalized_callsign==c.callsign or q.normalized_callsign==q.sent.operator then add('pota.self','A station or operator cannot work themselves.',true) end
    if q.sent.park~=c.location then add('pota.park','Contact park does not match this activation.',true) end
    if q.sent.station_region~=c.station_region then add('pota.location','Contact location does not match this activation.',true) end
    if not q.sent.operator or not valid_call(q.sent.operator) or not contains(c.operators,q.sent.operator) then add('pota.operator','Check the transmitting operator.',true) end
    if band(q,d)~=q.band then add('pota.band','Frequency does not match a supported band.',true) end
    if not radio_mode(q) then add('pota.mode','Choose a specific mode; Data is not an ADIF mode.',true) end
    if not parks(q.normalized_received.their_park or '') then add('pota.p2p','Check the other park references. Use commas between references.',true) end
    if q.uncertain then add('pota.uncertain','Check the copied exchange.',false) end
    for _,entry in ipairs({{q.received.rst_received,'received'},{q.sent.rst_sent,'sent'}}) do
        local text=entry[1] or ''
        if text~='' and (#text>8 or not text:match('^[%+%-]?%d+$')) then add('pota.report','Check the '..entry[2]..' signal report, or leave it blank.',true) end
    end
    return issues
end
local function keys(c,q)
    local result={};local mode=radio_mode(q)
    if not mode then return result end
    local refs=parks(q.normalized_received.their_park or '')
    if not refs then return result end
    for _,ref in ipairs(refs) do result[#result+1]={q.normalized_callsign,q.band,mode,q.utc_date..'|'..c.location..'|'..c.station_region..'|'..ref} end
    return result
end
local function evaluate_pota(input,d)
    local c=input.settings
    local result={contacts={},issues={},exports={},progress={}}
    local problems=validate(c,d)
    for _,p in ipairs(problems) do result.issues[#result.issues+1]=p end
    local seen,days,rows={},{},{}
    for _,q in ipairs(input.contacts) do
        local row={contact_id=q.id,duplicate=false,credits=0,points=0,duplicate_keys={},multiplier_keys={}}
        result.contacts[#result.contacts+1]=row
        if #problems==0 then
            local blocked=q.excluded or q.conflicted
            if q.conflicted then result.issues[#result.issues+1]=issue('conflict','This contact has conflicting edits.',q.id,true,true,true) end
            if q.excluded then result.issues[#result.issues+1]=issue('excluded','Excluded from activation export.',q.id,false,false,false) end
            if not blocked then
                local issues=checks(c,q,d)
                if input.report.as_of_utc and q.utc_date>input.report.as_of_utc then issues[#issues+1]=issue('pota.future','POTA does not accept future-dated contacts.',q.id,true,true,true) end
                for _,i in ipairs(issues) do result.issues[#result.issues+1]=i;blocked=blocked or i.blocks_score end
                days[q.utc_date]=days[q.utc_date] or 0
                if not blocked then
                    row.duplicate_keys=keys(c,q)
                    local refs=parks(q.normalized_received.their_park or '')
                    for n,key in ipairs(row.duplicate_keys) do
                        local encoded=table.concat(key,'\31')
                        if not seen[encoded] then seen[encoded]=true;row.credits=row.credits+1;days[q.utc_date]=days[q.utc_date]+1 end
                        local fields={contact_id=q.id,MY_SIG='POTA',MY_SIG_INFO=c.location,STATION_CALLSIGN=c.callsign,OPERATOR=q.sent.operator,MODE=radio_mode(q)}
                        if c.station_region~='' then fields.MY_STATE=c.station_region end
                        if refs[n]~='' then fields.SIG='POTA';fields.SIG_INFO=refs[n] end
                        if (q.received.rst_received or '')~='' then fields.RST_RCVD=q.received.rst_received end
                        if (q.sent.rst_sent or '')~='' then fields.RST_SENT=q.sent.rst_sent end
                        rows[#rows+1]=fields
                    end
                    row.duplicate=row.credits==0
                end
            end
        end
    end
    for day,total in pairs(days) do result.progress[#result.progress+1]={key=day,label=day..' UTC',current=total,target=10} end
    result.exports={{kind='adif',fields={as_of_utc=input.report.as_of_utc or ''},rows=rows}}
    return result
end
return {api_version=2,id='pota.activator.2026-11',
setup=function(d) return {default=d,per_handler={keys={}}} end, describe=function() local report=field('rst_received','Received report','Optional');report.required=false;local other=field('their_park','Other park','Optional');other.required=false;return {title='POTA activation',setup_fields={field('callsign','Station callsign','W1AW'),field('location','Park reference','US-0005')},sent_fields={field('park','Our park','US-0005')},received_fields={report,other},serial_required=false,exports={'adif'}} end,
 validate=validate,contact=function(input,d) return checks(input.settings,input.contact,d) end,
 keys=function(input) return keys(input.settings,input.contact) end,evaluate=evaluate_pota}
