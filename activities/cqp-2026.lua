local function validate(c,d)
    local common=common_settings(c,d);if common then return common end
    if not contains({'SO','SOA','MS'},c.category) then return setting_error('Choose SO, SOA or MS. Only one fixed station/radio is supported.',true) end
    if not d.counties[c.location] and (not d.regions[c.location] or c.location=='CA') then return setting_error('Enter a CA county code, state, province or DX.') end
    if c.category~='MS' and (#c.operators~=1 or c.logger~=c.operators[1]) then return setting_error('For SO/SOA, the operator and logger must be the same person.') end
    if c.category=='MS' and #c.operators<2 then return setting_error('MS requires at least two operators.') end
    return {}
end
local function contact_checks(c,q,d,issues)
    if not d.hf[q.band] then check(issues,'cqp_band',q,d) end
    local phone={['80m']=3600000,['40m']=7125000,['20m']=14150000,['15m']=21200000,['10m']=28300000}
    if q.mode_kind=='cw' and (d.counties[c.location] or d.us[c.location]) and phone[q.band] and q.frequency_hz>=phone[q.band] then check(issues,'cw_phone_segment',q,d) end
    if q.mode_kind~='usb' and q.mode_kind~='lsb' and q.mode_kind~='cw' then check(issues,'cqp_mode',q,d) end
    if not serial(q.received.serial) then check(issues,'received_serial',q,d) end
    if not serial(q.sent.serial) then check(issues,'sent_serial',q,d) end
    local locs=locations(q.normalized_received.location);local invalid=#locs==0;local seen={};local ca=false
    for _,loc in ipairs(locs) do
        if (not d.counties[loc] and not d.regions[loc]) or (#locs>1 and not d.counties[loc]) or seen[loc] then invalid=true end
        seen[loc]=true;ca=ca or d.counties[loc]~=nil
    end
    if invalid then check(issues,'received_location',q,d) end
    if not d.counties[c.location] and not ca then check(issues,'non_ca_contact',q,d) end
    if contains(locs,'CA') then check(issues,'ca_county',q,d) end
    if q.sent.location~=c.location then check(issues,'sent_location',q,d) end
    if c.category~='MS' and (q.sent.operator~=c.operators[1] or q.sent.logger~=q.sent.operator) then check(issues,'single_operator',q,d) end
    if q.sent.operator then
        if not contains(c.operators,q.sent.operator) then check(issues,'operator_not_listed',q,d) end
    else check(issues,'missing_operator',q,d) end
end
local function off_times(contacts,report,d,result)
    local ranges={};for _,r in ipairs(report.off_times) do ranges[#ranges+1]={r[1],r[2]} end
    table.sort(ranges,function(a,b) if a[1]==b[1] then return a[2]<b[2] end;return a[1]<b[1] end)
    local previous
    for _,r in ipairs(ranges) do
        if r[2]-r[1]<900*1000000000 or (previous and r[1]<previous) then
            result.issues[#result.issues+1]=issue('off_times','Off-times must not overlap and must last at least 15 minutes.',nil,true,false,true)
        else
            if r[1]<d.start or r[2]>d.finish then result.issues[#result.issues+1]=issue('off_time_dates','Off-time is outside the contest dates.') end
            for _,q in ipairs(contacts) do if not q.excluded and time(q)>=r[1] and time(q)<r[2] then result.issues[#result.issues+1]=issue('off_time_contact','A contact falls inside an off-time.',nil,true,false,true);break end end
            previous=r[2]
        end
    end
    local first,last
    for _,q in ipairs(contacts) do if not q.excluded then first=first and math.min(first,time(q)) or time(q);last=last and math.max(last,time(q)) or time(q) end end
    if first then
        local internal=0
        for _,r in ipairs(report.off_times) do internal=internal+math.max(0,math.min(r[2],last)-math.max(r[1],first)) end
        if last-first-internal>86400*1000000000 then result.issues[#result.issues+1]=issue('operating_span','Operating time exceeds 24 hours after off-times.',nil,true,false,true) end
    end
end
local function finish(c,contacts,report,d,result,context)
    if #report.bonuses>0 then result.issues[#result.issues+1]=issue('bonus','CQP has no bonus points. Remove these claims.',nil,true,false,true) end
    result.score.multiplier=math.min(count(context.mults),58)
    if c.category=='MS' and count(context.operators)<2 then result.issues[#result.issues+1]=issue('ms_roster','MS needs contacts logged by at least two operators.',nil,true,false,true) end
    if c.category~='MS' then off_times(contacts,report,d,result) end
    if report.include_export_plans==false then return end
    local rows={}
    for _,q in ipairs(contacts) do
        local locs=locations(q.normalized_received.location);if #locs==0 then locs={''} end
        for _,loc in ipairs(locs) do rows[#rows+1]={contact_id=q.id,location=loc,sent_serial=q.sent.serial or '',received_serial=q.received.serial or '',mode=mode(q) or '',excluded=q.excluded and 'true' or 'false'} end
    end
    result.exports={{kind='cabrillo',fields={['CONTEST']='CA-QSO-PARTY',['CATEGORY-OPERATOR']=c.category=='MS' and 'MULTI-OP' or 'SINGLE-OP',['CATEGORY-ASSISTED']=c.category=='SO' and 'NON-ASSISTED' or 'ASSISTED'},rows=rows},{kind='adif',fields={},rows={}}}
end
return {api_version=2,id='cqp.2026',setup=function(d) return {default=d,per_handler={keys={cqp=d.cqp,counties=d.cqp and d.counties or {}}}} end,describe=function(_,d) return description(d) end,
 contact=function(input,d) local issues={};common_contact(input.settings,input.contact,d,issues);contact_checks(input.settings,input.contact,d,issues);return issues end,
 keys=preview_keys,validate=validate,evaluate=function(input,d) return evaluate(input,d,validate,contact_checks,finish) end}
