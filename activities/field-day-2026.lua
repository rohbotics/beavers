local function validate(c,d)
    local common=common_settings(c,d);if common then return common end
    local tx,class=fd_class(c.category)
    if not tx then return setting_error('Enter a Field Day class, such as 2A.') end
    if c.location~='DX' and not d.sections[c.location] then return setting_error('Choose a valid Field Day section.') end
    local limit=(class=='D' or class=='E' or class=='F') and 100 or 500
    if c.power_watts>limit then return setting_error('Class '..class..' allows up to '..limit..' W.') end
    if class=='D' and c.power_source~='Commercial' then return setting_error('Use class E for emergency home power; class D uses mains power.') end
    if class=='E' and c.power_source=='Commercial' then return setting_error('Class E requires emergency power.') end
    local participants={[c.logger]=true};for _,op in ipairs(c.operators) do participants[op]=true end
    if class=='B' and count(participants)>2 then return setting_error('Class B allows two participants at most, including the logger.') end
    return {}
end
local function contact_checks(c,q,d,issues)
    if not fd_class(q.normalized_received.class or '') then check(issues,'received_class',q,d) end
    local section=q.normalized_received.section or ''
    if section~='DX' and not d.sections[section] then check(issues,'received_section',q,d) end
    if q.sent.class~=c.category or q.sent.section~=c.location then check(issues,'sent_exchange',q,d) end
    if time(q)<c.operating_start or time(q)>=c.operating_start+(c.late_setup and 27 or 24)*3600*1000000000 then check(issues,'operating_times',q,d) end
end
local bonuses={
 emergency={100,20,'ABCEF',false},media={100,1,'ABCDEF',true},public={100,1,'ABF',false},table={100,1,'ABF',false},
 ['sm-message']={100,1,'ABCDEF',true},messages={10,10,'ABCDEF',true},alternate={100,1,'ABEF',true},bulletin={100,1,'ABCDEF',true},
 education={100,1,'ADEF',true},official={100,1,'ABCDEF',true},agency={100,1,'ABCDEF',true},web={50,1,'ABCDEF',false},
 youth={20,5,'ABCDEF',true},social={100,1,'ABCDEF',true},safety={100,1,'A',true},responsibility={50,1,'BCDEF',true}}
local function finish(c,contacts,report,d,result)
    local tx,class=fd_class(c.category);local seen={}
    result.score.multiplier=c.power_watts<=5 and c.power_source=='BatteryRenewable' and 5 or (c.power_watts<=100 and 2 or 1)
    for _,b in ipairs(report.bonuses) do
        local spec=bonuses[b.code];local problem
        local label=d.bonus_labels[b.code] or b.code
        if not spec then problem='Bonus '..b.code.." isn't supported."
        else
            local cap=spec[2]
            if b.code=='emergency' then cap=math.min(tx,20) end
            if b.code=='youth' and class=='B' then cap=#c.operators end
            if seen[b.code] then problem=label..' is listed more than once.'
            elseif not spec[3]:find(class,1,true) then problem=label.." isn't available for this class."
            elseif b.quantity==0 or b.quantity>cap then problem='Check the quantity for '..label..': enter 1 to '..cap..'.'
            elseif spec[4] and not b.has_evidence then problem='Add evidence for '..label..'.'
            elseif b.code=='emergency' and c.power_source=='Commercial' then problem='Emergency power requires a source other than mains power.'
            elseif b.code=='education' and (class=='D' or class=='E') and report.participants<3 then problem='Education activity requires at least three participants for class D/E.'
            elseif b.code=='social' and report.participants<2 then problem='Social media requires at least two participants.' end
            seen[b.code]=true
        end
        if problem then result.issues[#result.issues+1]=issue('bonus.'..b.code,problem,nil,true,false,true)
        else result.score.bonus=result.score.bonus+spec[1]*b.quantity end
    end
    local rows={}
    for _,q in ipairs(contacts) do if not q.excluded then rows[#rows+1]={contact_id=q.id,mode=mode(q) or 'UNKNOWN'} end end
    result.exports={{kind='worksheet',fields={category=c.category,location=c.location},rows=rows},{kind='adif',fields={},rows={}}}
end
return {api_version=2,id='arrl.field-day.2026',setup=function(d) return {default=d,per_handler={keys={cqp=d.cqp,counties=d.cqp and d.counties or {}}}} end,describe=function(_,d) return description(d) end,
 contact=function(input,d) local issues={};common_contact(input.settings,input.contact,d,issues);contact_checks(input.settings,input.contact,d,issues);return issues end,
 keys=preview_keys,validate=validate,evaluate=function(input,d) return evaluate(input,d,validate,contact_checks,finish) end}
